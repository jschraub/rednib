# Workspace boundaries and review defaults

[Decision history](https://github.com/jschraub/rednib/issues/5) · [Glossary](../GLOSSARY.md)

This specification describes planned behavior. The CLI, TUI and future GUI share the same configuration rules. Every setting is available through files without opening an interface. The [configuration walkthrough](https://github.com/jschraub/rednib/issues/22) established four design rules:

1. Keep ordinary workflows usable without writing configuration.
2. Reuse installed tools, authentication and guidance wherever supported.
3. Let reviewers specify only what differs from the defaults.
4. Require a concrete use case before adding a configuration mechanism. Check whether existing preferences, skills or Markdown guidance already cover it.

## Browse a GitLab.com project

Set `gitlab_dependencies = true` under `[workspace]` to read GitLab merge request dependencies on refresh. This adds one paginated `glab api` lookup per open MR for inboxes with 2–32 open MRs. RedNib checks both endpoints against the visible project, MR IDs and commits. If a lookup fails, a blocker is hidden or a relationship is ambiguous, RedNib discards that batch of dependency data. Explicit groups and commit-based inference remain available. Dependency groups are temporary and grant no extra permissions.

Run `rednib --gitlab LOGIN GROUP/SUBGROUP/PROJECT` with an existing `glab`
sign-in. To start in the same project automatically, use:

```toml
[workspace]
gitlab = "sam"
gitlab_project = "studio/tools/editor"
# gitlab_token_env = "PERSONAL_GITLAB_TOKEN"
```

`gitlab_token_env` names an environment variable for the configured login.
Omit it to use the installed CLI account. RedNib checks the account and
project on each page and keeps the last complete snapshot during an outage.
GitLab and GitHub use separate caches for the same login and project.
When both are configured, GitHub opens by default. Use `--gitlab` to switch.

For a combined inbox, run `rednib --gitlab sam monitored`. Omit
`gitlab_project` to start there in a GitLab-only workspace:

```toml
[workspace]
gitlab = "sam"
gitlab_groups = ["studio/tools"]
gitlab_projects = ["studio/shared/api"]
gitlab_exclude = ["studio/tools/legacy"]

[workspace.discovery.modes]
direct = "both"
assigned = "ready"
```

Each refresh includes nested groups, skips archived and externally shared
projects during group discovery, and reads each project once per page.
Exclusions also apply to local follows. A failed page keeps the previous
snapshot. History tracks previously observed changes as they close or merge.

The preview shows GitLab's conflict flag and total user discussions.
The count includes resolved discussions. Pending mention and direct-address
to-dos trigger the shared attention rules. GitLab returns up to 10 pending
to-dos and 100 labels, reviewers and assignees per merge request in this
query. A re-request is detectable when successive refreshes show the
reviewer removed and added again.

`rednib open https://gitlab.com/studio/tools/editor/-/merge_requests/41`
previews one merge request, including a closed or merged one. Append
`--gitlab LOGIN` to select the account explicitly. Esc returns to the
project inbox. Use `follow` in place of `open` to save a local follow
without changing GitLab subscriptions. The link leaves the cached list of
open merge requests intact.

`!42` means merge request 42 in this project. Press Enter to read the
hosted diff without a Git checkout. Each page must match the account,
project, merge request, target branch and base/start/head commit IDs
from the inbox. If a revision moves, refresh and reopen. Esc returns to
the inbox. Collapsed and oversized patches remain unavailable. This
view supports local review. GitLab publication is still unavailable.

Use **Check new revisions** to inspect a newer comparison before applying
an update. Full-file reads use the original path at the pinned base and
the new path at the pinned head. GitLab.com Git caches are separate from
GitHub caches. Git uses its own SSH or HTTPS authentication. A fork commit
unavailable through the target project remains unavailable.

Save a patch snapshot with **Save offline snapshot**. To include source,
choose **Save changed files offline** in the review. Reopen it with
`rednib offline gitlab:sam studio/tools/editor 42 HEAD_SHA` using the full
pinned head ID. GitLab snapshots retain changed files. Whole-tree
preparation remains unavailable.

## Select a workspace

Every repository entry belongs to a workspace and uses one connection. A workspace can contain multiple GitHub and GitLab accounts. Each workspace keeps its credentials, review criteria, sessions, drafts, agent conversations, findings, history, caches and worktrees separate, even for the same repository. Published feedback comes from the host.

Show one active workspace and make its name visible. Support keyboard switching and `--workspace`. Pause synchronization when a workspace becomes inactive. Show ongoing agent activity and let explicitly started runs finish in their original workspace. Results stay there.

For `rednib open <url>`, honor an explicit workspace. Otherwise prefer the active workspace if it contains the repository. If multiple choices remain, ask the reviewer to select a workspace and connection before fetching. For an unconfigured repository, offer a temporary review through a compatible connection in the active workspace and an option to add it permanently. Temporary reviews use the same workspace defaults.

Workspace and connection identities survive renames. Removing a workspace preserves local review data by default. Creating another `work` workspace for a new employer gives it a fresh identity. It inherits no connections, drafts, settings or caches from the removed workspace. Recover the original workspace explicitly and separately. Verify account identity and repository access before reconnecting retained work to a host. [Local recovery](sessions.md#access-and-local-ownership) remains available offline. Permanent deletion is a separate operation. Show how many unpublished reviews it affects and require explicit confirmation.

## Configure without an interface

On Linux and macOS, use `$XDG_CONFIG_HOME/rednib`, falling back to `~/.config/rednib`. Support `--config <path>` for an explicit configuration file. Recognize `config.toml` and optional machine overrides in `config.local.toml`. Keep credentials, caches and unpublished work outside shared dotfiles. Respect read-only files.

When no configuration exists, offer setup or import. Create the default workspace automatically. The reviewer connects an account, chooses repositories and enters the inbox. Apply defaults and discover optional agents without requiring setup. Existing configuration skips onboarding.

Use `[workspace]` for the default workspace or `[workspaces.<name>]` for named workspaces. A `github` or `gitlab` account name selects the host and requests verified CLI credentials. Use named connections when needed to disambiguate accounts. Select repositories, organizations, groups and account-wide requests independently, with exclusions.

```toml
[appearance]
confirmation_seconds = 2
preset = "enhanced"
accent = "#FF91C8"
footer = false

[workspace]
github = "sam"
repositories = ["sam/api"]

[review]
agent = "opencode"
# model = "openai/model-id"  # Optional exact review model.
skills = ["code-review"]
criteria = ["~/standards/coding-preferences.md"]

[writing]
on_accept = true
style = "./standards/comments.md"
# model = "provider/model"  # Omit to use the review model.
```

With `review.model` set, **Check OpenCode readiness** looks for the exact `openai/model-id` in `opencode models --standalone`. A listing cannot establish access, subscription billing or permission to send code. Missing or ambiguous choices never select a substitute. Omit the setting to leave the choice to the runtime. The launch check requires independent evidence for the exact provider and model.

The writer checks the selected model against the runtime's approved writer models. An explicit model outside that list stops preparation. RedNib reads the Markdown style file again for each request. These checks run in isolated provider tests. The demo uses simulated wording and production assistance remains disabled.

Use an explicit top-level `include = ["work.toml"]` to split shared settings. Included files use the same TOML structure. A machine-local file can supply the connection and workspace selection while shared dotfiles contain only common preferences. Resolve paths relative to the declaring file, or accept absolute and home-relative paths.

Set `writing.on_accept = false` to accept a finding without requesting wording. This applies to the highlighted repository, including in a batch. Inside a demo diff, press `w` on an accepted finding to request or inspect wording. Only **Add to review** creates a local draft. Publication requires separate confirmation.

## Resolve preferences

V1 has no `[policy]` section, workspace allowlists or mandatory review criteria. RedNib provides no remote administration or remote deletion of local data.

For each preference, the most specific applicable value wins: built-in, global, workspace, repository, then individual review. Machine-local settings override shared values at the same scope. Omission inherits. Explicit `false`, `0` and `[]` override inherited values. A list replaces the entire earlier list, including skills and criteria files.

Use exact repository overrides, for example `[workspaces.work.overrides."studio/payments".review]`. Group discovery can enroll repositories without applying per-pattern settings. Select [named review profiles](findings.md#named-review-profiles) explicitly. Defer automatic profile selection by path or repository pattern.

Appearance presets include `terminal`, `dark` (also `rednib`), `light`, `enhanced`, `mono` and `ascii`. Individual appearance settings override the preset. Routine confirmations last two seconds by default. Set `confirmation_seconds` to a whole number from 1 to 65535 for a different interval, or `0` to keep the last confirmation visible. Errors take priority and do not use this timer.

Remember interface choices locally, including theme, footer visibility, pane sizes, last workspace, diff layout, keyboard preset and mouse preferences. Keep agent, model, depth, focus, style and investigation choices within the current review. Leave reviewer-maintained files untouched. V1 omits preference export and promotion between scopes.

For example, a reviewer can set Claude Code as the work default and select OpenCode for one repository or review. Show the effective agent before launch. Never silently substitute an agent or provider. All agents must satisfy the [Managed execution safeguards](agents.md).

Add the review brief and targeted instructions to the resolved guidance. Let the reviewer inspect and adjust the effective criteria before starting a run.

Repository-provided guidance requires explicit trust. Read approved guidance from the trusted target branch. Changes to those files in the proposed change do not become active automatically. Treat these files solely as guidance. They cannot select credentials or agents, authorize commands or change permissions.

## Authenticate and handle failures

Bind each connection to a credential source and expected account. Support existing `gh` or `glab` authentication, the operating system credential store, environment variables and external credential commands. Prefer existing CLI authentication when the account can be verified. Block a mismatched connection and explain how to correct it. Leave the user's CLI identity unchanged.

RedNib checks the configured credential source on each GitHub read operation. It reuses the verified account and HTTP connection in memory while the credential and workspace stay the same. A changed credential or a GitHub authentication rejection requires fresh account verification on the next read. Publication always verifies the account independently.

Delegate AI authentication to installed agents through supported interfaces. Discover their availability, authentication status and models. Resolve provider and model defaults at launch unless explicitly overridden. The writer inherits the review agent unless separately configured and always uses only supplied context. If an agent is absent, explain why it is unavailable and keep manual review working.

Use `skills` for all skill requirements, by installed name or path to `SKILL.md`. If a selected skill cannot be resolved, name it and block the affected run until the reviewer restores it or changes the selection. Manual review stays available.

The Managed OpenCode check currently accepts instruction-only skills beneath `$XDG_CONFIG_HOME/opencode/skills` (default `~/.config/opencode/skills`). A name such as `review` selects `review/SKILL.md`. An explicit path may also select a nested skill. Below the skills root, directory symlinks, extra files, executable Markdown and linked `SKILL.md` files block the check. Each Markdown file must contain nonempty UTF-8 text without NUL bytes and fit in 64 KiB.

Use existing coding standards as guidance for assessing the change. Instructions about committing or deployment grant no permissions. Avoid repeating instructions when the runtime confirms their inclusion. In the context preview distinguish inherited instructions, explicit additions, trusted repository guidance and inputs whose inclusion cannot be verified.

Resolve installed skills by name and read selected `SKILL.md` directories and external Markdown criteria in place. Use the installed agent's configuration for capabilities and permissions. RedNib can narrow existing permissions. Never rewrite the agent's settings. Keep discovery results in memory only and revalidate at launch. Reuse compatible trust decisions. For version-specific approvals, remember only the source, approved content identifier and scope.

Reload external edits after validation. Report invalid edits and retain the last valid preferences for the interface. When each agent starts, including after queueing, resolve current dotfiles, trusted instructions, skills and permissions. If required inputs are missing, invalid or no longer authorized, report the blocker instead of using stale values. Ordinary edits affect subsequent launches. If restrictions tighten, prevent further prohibited activity and cancel affected runs where supported.

## Inspect and validate configuration

- `rednib init` guides setup. Keep any files it creates minimal. Maintain examples in the documentation.
- `rednib config validate` checks syntax, types, known keys and internal references offline. Reject unknown settings with file, line and spelling suggestions where available. Check installed tools and skills separately.
- `rednib config show` and the command palette explain resolved values, their sources and previous values. Redact secrets from all output.
- `rednib doctor` checks machine readiness. Distinguish local diagnostics from network checks, inference and consequential actions.

Derive the editor schema from the application's configuration definitions. V1 has no format version field or migration framework.
