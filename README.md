# RedNib

RedNib is a planned Rust terminal application for reviewing GitHub pull requests and GitLab merge requests on Linux and macOS.

Start with a queue of review requests, read the diff, and submit feedback from the terminal. Reviewers can ask an agent to check a change against their usual criteria and instructions specific to that review. The reviewer controls what gets published. Manual review works independently of agent setup.

The first workflow targets GitHub with OpenCode using OpenAI on CachyOS. Next comes GitLab with Claude Code on macOS. Standalone Codex support follows.

## Project status

RedNib is in design. Follow the [Wayfinder map](https://github.com/jschraub/rednib/issues/1) for open decisions. See the [workspace specification](docs/workspaces.md), [review inbox](docs/inbox.md), [review sessions](docs/sessions.md), [repository access](docs/repositories.md), [agent permissions](docs/agents.md) and [glossary](GLOSSARY.md).

Licensed under the [MIT License](LICENSE).
