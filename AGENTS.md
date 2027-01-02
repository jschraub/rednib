# Working on RedNib

RedNib is a local-first Rust review TUI for Linux and macOS. During [Wayfinding](https://github.com/jschraub/rednib/issues/1), keep experiments disposable and production implementation separate. Use synthetic examples in public artifacts.

## Develop on main

Treat `main` as the development channel. Users who build from it expect unfinished features and occasional regressions. Trust them to decide what to try.

- Ship usable functionality in the standard build as soon as it passes the relevant tests. Keep PRs small and independently reviewable.
- Prefer sensible defaults and ordinary configuration. Require a feature flag, environment variable or special build only when it addresses a specific risk.
- Document how to try experimental features, what works and which limitations remain. Reserve full release-readiness checks for official releases.
- Protect local work, credentials and private material at every stage. Keep publication under explicit reviewer control and prevent unexpected charges. Never silently switch billing routes.

## Before changing behavior

Read [the glossary](GLOSSARY.md) for domain terms. Use the [specification index](README.md#project-status) to find the affected workflow. If a change contradicts an agreed decision, surface the conflict before proceeding.

- For UI changes, follow [reviewer experience](docs/experience.md). Keep common actions visible, every action keyboard-accessible and focus clear on narrow screens. Explain disabled commands. Put diagnostics under Details.
- For account selection, configuration or repository access, check [workspaces](docs/workspaces.md) and [repositories](docs/repositories.md). Preserve existing credentials, personal settings and developer clones.
- For queue or revision changes, check [inbox](docs/inbox.md) and [sessions](docs/sessions.md). Preserve unpublished work and its original anchors.
- For inference, tool access or generated feedback, check [agent permissions](docs/agents.md) and [findings](docs/findings.md). Keep manual review usable without agents. Send only authorized context. Require explicit selection for extra files, clipboard contents or screen context.
- For remote writes, follow [submission and recovery](docs/submission.md). Only the reviewer authorizes publication. Accepting a finding, approving wording and submitting a review are separate decisions.

## Code and state

- Before changing crate boundaries, domain types, state transitions, adapters, configuration resolution, persistence or tests, follow the [Rust architecture and testing rules](docs/architecture.md).
- Keep review decisions pure. Return commands as data, feed execution outcomes back as events and test the resulting state and commands without I/O.
- Give mutable state one owner. Derive the next value and retain the original until validation and persistence succeed. Define defaults and precedence once. Distinguish omitted settings from explicit `false`, `0` and `[]`.
- Navigation and search must never initiate inference or publication. Associate asynchronous results with their originating request, session and revision. A late result cannot replace a newer draft or steal focus.
- Refresh state on reconnect. Never replay writes, credentials or inference requests automatically. Verify uncertain outcomes before offering a retry. Distinguish unknown, unavailable, stale and disabled states.
- Report the failed operation and recovery options. Keep credentials, private payloads and personal settings out of logs.

## Verification and delivery

- Use the [rednib-screenshots skill](.opencode/skills/rednib-screenshots/SKILL.md) for PRs only when reviewers need to see a visual change in RedNib. Otherwise, provide test or command output.
- Test decisions without a terminal or live account. Reproduce bugs at the caller boundary with a failing regression test before fixing them. Use disposable homes, repositories and fake services.
- Report what passed, what was skipped and what still needs a live account, terminal or filesystem. Verify installed behavior before claiming deployment success.
- Preserve unrelated work. Get explicit approval for package operations, installation, restarts, authentication changes, deployment and hardware changes.
- Commit and push only when requested. Stage only agreed changes. Use the contributor's GitHub noreply identity. Omit AI attribution from commits, pull requests and comments.
