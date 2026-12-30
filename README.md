# RedNib

RedNib is a planned Rust terminal application for reviewing GitHub pull requests and GitLab merge requests on Linux and macOS.

Start with a queue of review requests, read the diff, and submit feedback from the terminal. Reviewers can ask an agent to check a change against their usual criteria and instructions specific to that review. The reviewer controls what gets published. Manual review works independently of agent setup.

The first workflow targets GitHub with OpenCode using OpenAI on CachyOS. Next comes GitLab with Claude Code on macOS. Standalone Codex support follows.

## Project status

RedNib is in design. Follow the [Wayfinder map](https://github.com/jschraub/rednib/issues/1) for open decisions.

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
