# RedNib

RedNib is a planned Rust terminal application for reviewing GitHub pull requests and GitLab merge requests on Linux and macOS.

Start with a queue of review requests, read the diff, and submit feedback from the terminal. Reviewers can ask an agent to check a change against their usual criteria and instructions specific to that review. The reviewer controls what gets published. Manual review works independently of agent setup.

The first workflow targets GitHub with OpenCode using OpenAI on CachyOS. Next comes GitLab with Claude Code on macOS. Standalone Codex support follows.

## Project status

RedNib is in early development. Follow the [V1 roadmap](https://github.com/jschraub/rednib/issues/24) and [Wayfinder map](https://github.com/jschraub/rednib/issues/1).

Run `cargo run --locked` from the checkout in a Linux or macOS terminal with current stable Rust. The inbox uses synthetic changes only. It needs no account, agent or Git access. Press `q` to quit.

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
