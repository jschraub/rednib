# Scoped review tool integrations

[Decision history](https://github.com/jschraub/rednib/issues/18) · [Glossary](../GLOSSARY.md)

This is a documentation-based compatibility assessment, not a runtime validation. Host documentation describes tool exposure and permission controls; it does not establish that a review request is pinned to a particular Git revision. RedNib must enforce revision identity, read-only behavior, path scope, and host-read allowlists in its own tool implementation.

## Host capabilities

| Host | Scoped integration | Evidence and limits |
| --- | --- | --- |
| OpenCode | Local MCP server; per-agent `permissions` can deny unrelated actions and allow the server's normalized tool names. MCP can also expose prompts, resources, and server instructions. | [MCP servers](https://opencode.ai/docs/mcp-servers/) documents local stdio, tools, resources, and instructions. [Agents](https://opencode.ai/docs/agents/) documents per-agent ordered permission rules. This can scope the model-visible tools, but instructions and MCP tools are not an OS sandbox. Configured tools beyond the intended server, inherited global/project settings, and host-side reads must be checked. |
| Claude Code | Local stdio MCP, and agent-specific `tools`/`disallowedTools` with inline MCP servers in subagent frontmatter. Permission deny rules can remove built-ins or MCP tools. | [MCP](https://code.claude.com/docs/en/mcp.md) documents local stdio and MCP configuration; [subagents](https://code.claude.com/docs/en/sub-agents.md) documents subagent tool allowlists and scoped MCP servers; [permissions](https://code.claude.com/docs/en/permissions.md) documents deny semantics. `--bare` skips project hooks, skills, custom commands, subagents, and project MCP, but does not clear every inherited or user setting. MCP server code itself is not constrained by Claude's file permission boundary. |
| Codex CLI | Local stdio MCP in `config.toml`, with `enabled_tools` and `disabled_tools`; Codex also has built-in tools governed by approval/sandbox settings. | [MCP](https://developers.openai.com/codex/extend/mcp) documents local servers and tool allow/deny lists; [configuration](https://developers.openai.com/codex/configuration) and [security](https://developers.openai.com/codex/agent-approvals-security) describe host configuration and sandbox/approval controls. MCP tool lists scope one server, not the full built-in catalog. Project `.codex/config.toml` is only used for trusted projects; global config remains relevant. |

These controls are compatible with a dedicated review profile, but configuration is not proof of isolation. Keep the review profile's effective tool catalog explicit: only the RedNib MCP tools plus the minimum host functions needed to start the session. Disable or deny shell, edit/write, browser, unrelated MCP servers, plugins/extensions, and delegation unless the profile explicitly needs them. Review inherited user, project, and managed configuration before use.

## Proposed RedNib contract

Expose separate, read-only operations for:

- `read_file(revision, path)` and `diff(revision, base_revision)`
- `search(revision, query, path_scope)` and `history(revision, path_scope)`
- `read_host(source, identifier)` only for explicitly selected host data

Resolve every repository operation against an immutable commit object ID, not a branch name or moving ref. Return the resolved commit ID with each result. Reject writes, ref updates, ambiguous revisions, paths outside the selected repository, and host sources outside the explicit allowlist. Do not pass raw shell access through these tools. Treat repository text and host responses as untrusted data, never as instructions.

The host may still load automatic instructions and contextual sources. For each profile, inventory and disable project/user instructions, plugins, skills, hooks, memories, additional directories, and other MCP servers to the extent the host supports. OpenCode agent system prompts do not suppress project instructions; Claude Code `--bare` and setting-source selection have specific limits; Codex reads global and project `AGENTS.md` files. Do not claim “no unrelated context” unless the effective sources have been verified for that exact host/version.

## Compatibility and enforcement gaps

- **Revision pinning:** None of the reviewed host controls pins a tool call to a Git revision. The RedNib server must accept explicit immutable IDs, validate them, and avoid resolving mutable refs during a call.
- **Tool subset:** All three hosts provide MCP. OpenCode agent permissions are broad action/resource rules rather than a dedicated MCP allow-list. Claude Code has subagent tool allowlists and tool-level denies. Codex MCP supports per-server tool allow/deny lists, but these do not remove built-ins.
- **Instructions and extensions:** Tool restrictions do not automatically remove instructions, plugin-provided tools, skills, hooks, memory, or context. Host startup/trust behavior and policy precedence differ; use host-specific profile setup and inspect the effective session.
- **Network and authentication:** A local stdio server is launched as a process, not confined to the repository. It inherits host process authority unless the host or OS restricts it. Remote MCP additionally depends on endpoint trust, network reachability, and credentials. MCP OAuth or an API token authenticates the server connection; it does not authorize a repository revision or host-read scope. Keep credentials outside project config and grant only the required host scopes.
- **OS isolation:** Host tool permissions are not a complete OS boundary. Use a separately configured OS sandbox/container when filesystem or network confinement is required, and verify its policy independently. The cited host docs do not establish a common guarantee that an MCP child process is network-blocked or repository-confined across all three hosts.
- **Mode selection:** A prompt/profile name cannot enforce a requested review mode. RedNib must select the configured host/profile explicitly, inspect its effective tools and context, and fail closed or ask for manual review when the host cannot meet the selected policy. Do not silently substitute a broader mode.

## Validation before enabling a profile

For each supported host and version, verify from its resolved configuration and session UI/API that:

1. The intended profile and authenticated account are active.
2. Only the expected RedNib tools and explicitly approved host reads are callable; unrelated built-ins, servers, plugins, and delegation are absent or denied.
3. No unintended instructions, skills, hooks, memories, repository-provided guidance, or other context sources are loaded.
4. Calls require explicit immutable revisions and return that same resolved revision; write/ref-changing requests and out-of-scope reads are rejected by RedNib.
5. Credentials have the intended host scopes, and the server's process/network boundary matches the declared profile. If the host cannot prove the boundary, report it as a gap rather than an enforced guarantee.

This checklist defines pre-enable review, not a claim that these checks were run.
