# Workspace boundaries and review defaults

[Decision history](https://github.com/jschraub/rednib/issues/5) · [Glossary](../GLOSSARY.md)

This specification describes planned behavior. The CLI, TUI and future GUI share the same configuration rules. Every setting is available through files without opening an interface.

## Select a workspace

Every repository entry belongs to a workspace and uses one connection. A workspace can contain multiple GitHub and GitLab accounts. Each workspace keeps its credentials, review criteria, sessions, drafts, agent conversations, findings, history, caches and worktrees separate, even for the same repository. Published feedback comes from the host.

Show one active workspace and make its name visible. Support keyboard switching and `--workspace`. Pause synchronization when a workspace becomes inactive. Show ongoing agent activity and let explicitly started runs finish in their original workspace. Results stay there.

For `rednib open <url>`, honor an explicit workspace. Otherwise prefer the active workspace if it contains the repository. If multiple choices remain, ask the reviewer to select a workspace and connection before fetching. For an unconfigured repository, offer a temporary review through a compatible connection in the active workspace and an option to add it permanently. Apply the same policy to temporary reviews.

Workspace and connection identities survive renames. Removing a workspace preserves local review data by default. Creating another `work` workspace for a new employer gives it a fresh identity. It inherits no connections, drafts, settings or caches from the removed workspace. Recover the original workspace explicitly and separately. Verify account identity and repository access before reconnecting retained work to a host. [Local recovery](sessions.md#access-and-local-ownership) remains available offline. Permanent deletion is a separate operation. Show how many unpublished reviews it affects and require explicit confirmation.

## Configure without an interface

On Linux and macOS, use `$XDG_CONFIG_HOME/rednib`, falling back to `~/.config/rednib`. Support `--config <path>` for an explicit configuration file. A single `config.toml` can define all settings. Includes, separate files and directories are optional. The following layout illustrates a split configuration:

```text
config.toml
config.local.toml
keybindings.toml
themes/
profiles/
workspaces/<name>/
    workspace.toml
    workspace.local.toml
    connections.toml
    repositories.toml
    criteria.md
    profiles/
```

Optional `.local.toml` files override preferences at their corresponding scope, such as executable paths and cache locations. Keep machine overrides, credentials, caches and unpublished review data out of shared dotfiles. Respect read-only configuration. Preserve comments, formatting and key order when editing TOML.

When no configuration exists, offer setup or import. Create the default workspace automatically. The reviewer connects an account, chooses repositories and enters the inbox. Apply the default inbox and review settings and discover optional agents without requiring setup. Offer customization later. Support `rednib init --defaults` for noninteractive setup. Existing configuration skips onboarding.

## Resolve preferences and enforce policy

Workspace policy means preferences and restrictions the reviewer controls locally. RedNib provides no remote administration or remote deletion of local data.

For each preference, the most specific applicable value wins: built-in, global, workspace, repository, then individual review. A workspace can restrict agents, providers, models, execution, external context and untrusted instructions. Repository settings may tighten these restrictions. Local overrides and individual reviews cannot bypass them.

For example, if a work workspace permits only Claude Code, a repository preference for OpenCode cannot authorize sending code to OpenCode. Explain the conflict and allow manual review. Never silently substitute an agent or provider.

Combine global criteria, workspace criteria, repository criteria, selected profiles and instructions for the proposed change. A workspace can disable inheritance of global criteria and global profiles independently. Preview the effective criteria before starting a run. Allow the reviewer to disable optional criteria while retaining mandatory workspace requirements.

Repository-provided `.rednib/criteria.md` and `.rednib/profiles/` require explicit trust. Read approved guidance from the trusted target branch. Changes to those files in the proposed change do not become active automatically. Treat these files solely as guidance. They cannot select credentials or agents, authorize commands or change policy.

## Authenticate and handle failures

Bind each connection to a credential source and expected account. Support existing `gh` or `glab` authentication, the operating system credential store, environment variables and external credential commands. Prefer existing CLI authentication when the account can be verified. Block a mismatched connection and explain how to correct it. Leave the user's CLI identity unchanged.

Delegate AI authentication to installed agents through supported interfaces. Discover their availability, authentication status and models. If an agent is absent, explain why it is unavailable and keep manual review working.

Resolve installed skills by name and read selected `SKILL.md` directories and external Markdown criteria in place. Use the installed agent's configuration for capabilities and permissions. RedNib can narrow existing permissions. Never rewrite the agent's settings. Keep discovery results in memory only and revalidate at launch. Reuse compatible trust decisions. For version-specific approvals, remember only the source, approved content identifier and scope.

Reload external edits after validation. Report invalid edits and retain the last valid preferences for the interface. When each agent starts, including after queueing, resolve current dotfiles, trusted instructions, skills and permissions. If required inputs are missing, invalid or no longer authorized, report the blocker instead of using stale values. Ordinary edits affect subsequent launches. If restrictions tighten, prevent further prohibited activity and cancel affected runs where supported.

Provide `rednib config validate`, `rednib config show --effective` and `rednib doctor` for validation, resolved preferences and integration diagnostics. Show the current source of each effective value where available. Redact secrets from all output.
