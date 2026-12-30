# Managed OpenCode feasibility probe

Run `python3 prototype-managed.py` on Linux with Bubblewrap, Git, Python 3 and OpenCode v2.6.7 in `/usr/bin`. Keep Python assertions enabled. Three disposable namespaces use loopback providers and synthetic repositories. The fixture tests one MCP read, a denied path, hidden write and publication calls, title generation and independent results. Search and history use direct fixture checks. The skill check models a single approved Markdown file.

`python3 prototype-managed.py --live` uses the installed OpenAI account and consumes inference allowance. Only run it with explicit consent. It pipes the OpenAI credential export into a disposable standalone OpenCode import and uses the host network. It sends a synthetic Rust example and checks for a JSON finding. Model wording can vary. The fixture MCP server includes a dummy publication marker for testing.

This experiment cannot establish credential refresh safety, network confinement, general filesystem or plugin safety, or macOS support. Never use it with real review material. See [the decision and release checks](docs/agents.md#opencode-launch-decision).
