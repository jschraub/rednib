# OS sandboxing after V1

[First follow-up after V1](https://github.com/jschraub/rednib/issues/386) · [V1 permissions](agents.md)

Keep one Rust policy for approved reads, temporary writes, network destinations and process cleanup. Retain Bubblewrap on Linux. Evaluate Seatbelt on Apple Silicon against the same hostile-input tests before claiming equivalent protection. Test the installed agent and the process that sends provider requests separately. The [OpenCode experiment](opencode-feasibility.md) showed that isolating a client leaves its host service outside that boundary.

## Compare native adapters with Anthropic Sandbox Runtime

[Anthropic Sandbox Runtime](https://github.com/anthropics/sandbox-runtime/blob/main/README.md) uses [Bubblewrap on Linux](https://github.com/anthropics/sandbox-runtime/blob/main/src/sandbox/linux-sandbox-utils.ts), [Seatbelt on macOS](https://github.com/anthropics/sandbox-runtime/blob/main/src/sandbox/macos-sandbox-utils.ts) and proxies for network filtering. [Codex](https://developers.openai.com/codex/sandboxing/) uses the same platform split.

Anthropic’s runtime allows reads by default. Start with broad read denials and test every exception. Linux can bind a substitute file over a credential file. On macOS, the runtime denies the read instead. Check how each agent handles that denial during authentication and renewal.

## Verify macOS independently

- Apple [deprecated `sandbox-exec` and `sandbox_init_with_parameters`](https://developer.apple.com/forums/thread/777509). Check availability on the supported OS version. [App Sandbox](https://developer.apple.com/documentation/security/app-sandbox) uses application entitlements. RedNib needs to launch an independently installed agent.
- Test [system service exceptions](https://github.com/anthropics/sandbox-runtime/blob/main/README.md#security-limitations). Access to `trustd` affects network restrictions. Apple Events and Launch Services can launch applications outside the sandbox.
- If neither a native adapter nor Anthropic’s runtime can enforce the policy, evaluate lightweight virtualization and its impact on installation, sign-in and organization policy.

Replay the [Linux prototype](https://github.com/jschraub/rednib/issues/23) and [launcher-death tests](https://github.com/jschraub/rednib/pull/378) per platform. Verify that a malicious diff cannot read an excluded file, capture clipboard contents, reach an unapproved destination or publish feedback. Refuse sandboxed execution when a required restriction is unavailable. Keep manual review available.
