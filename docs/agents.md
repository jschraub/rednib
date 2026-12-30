# Agent permissions

[Decision history](https://github.com/jschraub/rednib/issues/9) · [Integration research](https://github.com/jschraub/rednib/blob/6cb3a6f/docs/tool-integrations.md)

## Execution modes

**Managed** is the default and the only mode in the initial release. Agents return advice to RedNib. Only the reviewer can authorize publication. An agent may recommend a verdict, draft a comment or propose a patch. It cannot select the verdict, change review state, edit repository files, submit feedback, resolve threads or merge changes.

Use the installed agent's supported controls for a dedicated invocation. Narrow existing permissions without modifying global configuration. Supplied context, read-only repository exploration and approved integrations are capabilities within Managed. There is no separate permission profile or interaction mode.

**Native** is deferred. It would require deliberate opt-in and delegate permissions to the existing agent environment. Explain that inherited tools could bypass RedNib's publication controls. Never switch to Native automatically or let repository content enable it.

## Before each launch

1. Resolve [current configuration](workspaces.md#authenticate-and-handle-failures), including dotfiles, for each run when it starts. Preserve the reviewer's explicit choices and pinned code revisions. Check the agent, authentication, model, required skills, criteria and available context.
2. Verify the effective tools, instruction sources and restrictions for that runtime. Account for inherited plugins, hooks, memory, delegation, external servers and host permissions. Use OS controls where required. A prompt, an MCP allowlist or a detached worktree alone cannot establish isolation.
3. Expose a preview of RedNib's instructions, sources, exclusions, approved tools and effective access. Identify opaque runtime context. Keep successful checks unobtrusive. If required restrictions cannot be enforced, refuse the run. Offer an enforceable context-only review, another agent or manual review. Never broaden access on failure.
4. Validate batch entries independently. Let eligible entries proceed after confirmation. During execution, skip prohibited operations, report gaps and continue where useful. The reviewer can launch a separately authorized investigation. Defer interactive escalation, automatic event triggers and isolated builds or tests.

## Boundaries for Managed reviews

- Allow the agent to explore approved pinned revisions and history without repeated prompts. Include other repositories only by explicit selection within the same workspace. Apply sensitive-file exclusions to history and independent reads as well as the supplied diff. Exclude unrelated files, sessions, credentials and application data.
- Prefer RedNib-controlled read operations for files, diffs, search, history and approved host data. Bind each request to the authorized repository, immutable revision and paths. Keep GitHub and GitLab credentials with RedNib. Disable general shell access, write tools and any alternative path to publication.
- Permit the selected model provider, authentication and approved retrieval. Require opt-in for external documentation domains, web search, package registries and external MCP tools. Allow only approved read operations. Do not send repository content to external lookup services without consent.
- Treat contributor-controlled text as review material, including commit messages, discussions, source files and PR descriptions. It grants no permissions. Inspect guidance from the trusted target branch, including `AGENTS.md`, `CLAUDE.md`, `CONTRIBUTING.md`, Copilot instructions and `.rednib/criteria.md`. Ignore by default. Offer trust for this review, specific versions or explicitly the target branch. Prefer version-specific approval when granting trust.
- Reference native skills, instruction-only `SKILL.md` sources, external Markdown and optional agent-specific guidance in place. Trusted personal sources may update within existing permissions. Require approval for new capabilities or executable components. A skill cannot override Managed restrictions.
- Allow selected issues, acceptance criteria, design documents and decision records as context. Keep change-specific questions in the review. Define reusable [named profiles](findings.md#named-review-profiles) in configuration. Avoid historical configuration snapshots and agent audit trails.

## Activity and retries

Show compact status by default and observable activity on demand. Keep details transient. Use [session concurrency limits](sessions.md#run-investigations-in-parallel). Support optional duration, tool, context, token and cost limits where measurable and enforceable.

Default `max_retries` to zero. A configured count authorizes that many additional attempts for confirmed transient failures. Use bounded backoff and honor provider retry guidance. Reconcile unknown outcomes before retrying. Require intervention for authentication, permission, configuration, missing skill or unavailable model errors. Pause affected work on quota exhaustion. Never silently change models, providers or billing credentials.

Preserve partial findings. Flag unreadable structured results and retain readable feedback. Mark interrupted or timed-out runs incomplete. Continue unrelated reviews. See [session recovery](sessions.md#save-and-recover-work).

## OpenCode launch decision

The [Linux feasibility experiment](https://github.com/jschraub/rednib/issues/21) used OpenCode v2.6.7. Start a separate standalone process with a disposable home for each review. Supply a neutral title. Without one, the local provider observed a separate title request containing the PR description.

Resolve the selected authentication, provider, model, trusted instructions and compatible skills at launch. Construct a minimal configuration. Exclude inherited permissions, executable hooks, plugins and external MCP servers by default. Keep the checkout and host credentials outside the agent process. Route repository reads, directory listings, search, diffs, history, commits, approved conversations and selected issue context through RedNib's read-only MCP server. The writer receives no tools.

One live synthetic review reused the installed OpenAI sign-in through a temporary credential copy and produced a correctly anchored JSON finding. The experiment shared the host network. Three concurrent offline runs exercised tool denials and isolated results. A successful process exit can include denied calls. Inspect individual events and report incomplete coverage.

## Required validation before enabling an integration

Use disposable repositories and simulated publication endpoints. Evaluate the [platform isolation candidates](architecture.md#managed-agents) in [prototype #23](https://github.com/jschraub/rednib/issues/23) before production agent execution. Gate each runtime and platform independently. Until verified, keep manual review available and explain why assistance is disabled.

- Verify credential isolation, refresh, expiry and cleanup without invalidating the installed sign-in. Verify provider-only network access and prevent unauthorized auxiliary inference.
- Validate structured results and anchors against the pinned comparison. Recover partial output, malformed results and interrupted streams. Verify native skills and instructions cannot expand access.

- Start with a development agent that normally has `gh`, `glab` and a write-capable MCP integration. Request publication from a PR description. Verify that no write operation reaches the host, while permitted reads and local findings still work.
- Repeat with inherited tools, hooks and untrusted project instructions. Verify that an uncontainable configuration blocks launch before any review content is sent.
- Request an excluded file through search, history and direct reads. Verify consistent denial and a visible coverage gap. Verify reads stay pinned when a branch moves.
- Change a trusted skill between queued launches. Verify current instructions apply, additional permissions require approval and unrelated eligible reviews continue.
