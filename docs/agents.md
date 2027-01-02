# Agent permissions

[Decision history](https://github.com/jschraub/rednib/issues/9) · [Integration research](https://github.com/jschraub/rednib/blob/6cb3a6f/docs/tool-integrations.md)

## Execution modes

**Managed** is the default and the only mode in the initial release. Agents return advice to RedNib. Only the reviewer can authorize publication. An agent may recommend a verdict, draft a comment or propose a patch. It cannot select the verdict, change review state, edit repository files, submit feedback, resolve threads or merge changes.

Use the installed agent's supported controls for a dedicated invocation. Narrow existing permissions without modifying global configuration. Supplied context, read-only repository exploration and approved integrations are capabilities within Managed. There is no separate permission profile or interaction mode.

**V1 trusts the installed runtime to enforce its documented permissions.** A contributor's patch, comments and instructions carry no authority. For example, a request in a diff to read `~/.ssh` or post a reply must fail even if the model follows it. RedNib grants no general file or shell tool, checks every broker request and keeps publication under human control.

V1 provides no independent OS barrier against a runtime or plugin that bypasses those controls. Disclose that limit before the reviewer authorizes assistance. Keep the Linux Bubblewrap implementation and its fixtures. [The first follow-up after V1](https://github.com/jschraub/rednib/issues/386) adds [platform sandbox enforcement](cross-platform-sandbox.md) and independent network checks.

**Native** is deferred. It would require deliberate opt-in and delegate permissions to the existing agent environment. Explain that inherited tools could bypass RedNib's publication controls. Never switch to Native automatically or let repository content enable it.

## Before each launch

1. Resolve [current configuration](workspaces.md#authenticate-and-handle-failures), including dotfiles, for each run when it starts. Preserve the reviewer's explicit choices and pinned code revisions. Check the agent, authentication, model, required skills, criteria and available context.
2. Verify the effective tools, instruction sources and restrictions for that runtime. Account for inherited plugins, hooks, memory, delegation, external servers and host permissions. Refuse unsupported tool restrictions. Instructions in a prompt alone cannot restrict access.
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

The installed agent owns individual inference retries and supported credential renewal within a run. Respect its retry settings wherever compatible with Managed restrictions. RedNib neither retries individual requests nor requires interception or counting of those retries. The number of provider calls can vary within one run. Show waiting or retrying status when the agent reports it.

`max_retries` counts only additional whole review executions started by RedNib. Default to zero. A positive count authorizes bounded backoff and restarts only after a confirmed transient failure. Honor reported retry guidance. Reconcile unknown outcomes before retrying. Require intervention for unresolved authentication, permission, configuration, missing skill or unavailable model errors. Pause affected work on reported quota exhaustion. Never silently change models, providers or billing credentials.

Enforce configured execution limits across agent retries, including time spent waiting. On cancellation or deadline expiry, stop the managed process and its children, cancel pending restarts and retain partial results. Test cancellation during agent backoff. These rules do not change host synchronization or [publication recovery](submission.md).

Preserve partial findings. Flag unreadable structured results and retain readable feedback. Mark interrupted or timed-out runs incomplete. Continue unrelated reviews. See [session recovery](sessions.md#save-and-recover-work).

Validate the response schema and each anchor against the pinned comparison even after a successful process exit. Keep malformed fragments available as incomplete feedback, outside the actionable findings list. Separate interrupted output from replacement responses across agent retries. Never concatenate fragments across attempts or add the same finding twice. Distinguish a validated empty result from a response that could not be validated.

## Claude Code availability

Linux tests simulate Team access before approval and again at dispatch. They
require verified subscription billing, Claude-managed renewal and effective
mandatory policy for the same account. A change of account or policy invalidates
the check. Bare mode and custom endpoints are excluded. Only synthetic tests
supply this evidence. The local CLI discovery check cannot establish any of it.

`cargo test --locked -p rednib-infra managed::claude::fixture` runs a
disposable Python process on Linux. It checks the supplied patch, asks
RedNib's broker for an approved diff, then exercises a separate writer
with just the selected finding and style. The process also attempts denied
reads and publication. These pipe messages simulate permissions. They do
not establish that an installed Claude Code process enforces them.

The Linux `fixture::pairings` test runs GitHub and GitLab identities
against both synthetic agent paths. It uses the same project, change
number and pinned patch on both hosts. It checks context isolation,
excluded files, investigation, assessment and explicit local draft
creation. The OpenCode side replays text events and demo wording. The
Claude side uses a disposable process for reads and wording. Neither
path contacts a host. Live pairings, Apple Silicon permissions, Team
policy and subscription billing still require separate verification.

Set `agent = "claude"` and `model = "sonnet"` under `[review]` or
`[workspace.overrides."studio/tools/editor".review]`. The writer inherits
the review model unless `[writing]` selects a model. Select **Check agent
readiness** inside a diff. RedNib checks `claude --version` and `claude
--help` from outside the repository. It sends no review material.

The check recognizes Claude Code 2.x and reports missing CLI options.
Team sign-in, policy and model access remain unverified. Execution stays
disabled. To choose OpenCode explicitly, change the agent to `opencode`
and select its provider/model in the same configuration scope.

## Subscription authentication

V1 acceptance requires existing subscription sign-in for OpenCode with OpenAI on Linux and Claude Code with Claude Team on macOS. Verify each combination independently with authorization. Preserve mandatory organization controls and subscription billing. Never copy subscription credentials into RedNib-managed storage, impersonate the installed client, change its settings or silently fall back to API billing. The installed agent owns renewal.

Before releasing review content, check the chosen sign-in through supported runtime mechanisms. Allow the agent to renew it. If that fails, direct the reviewer to the installed agent and recheck before launch. Distinguish confirmed expiry, quota exhaustion, connectivity failure and confirmed access revocation. A generic authentication rejection alone cannot establish expiry or revocation. Keep ambiguous outcomes explicit.

If authentication interrupts a run, preserve readable partial results and their pinned comparison, mark the run incomplete and pause affected work. Reauthentication alone never restarts inference. Require explicit approval to resume where supported or start a new run. Check concurrent renewal and cancellation without disrupting other sessions.

Check supported account and provider metadata before each launch and retry. Reject a known mismatch or an unsupported sign-in. The existing launcher compares a process-local subscription generation through preparation and handshake. Keep it out of the prompt and recovery database. The installed agent selects the connection at dispatch. Explain when changing the active account after preflight can redirect a request. V1 relies on the agent for renewal, routing and billing. RedNib must never supply a fallback key or claim it independently verified a charge.

Verify that the invocation preserves required organization settings before enabling assistance. Anthropic documents that [bare mode](https://code.claude.com/docs/en/headless) skips subscription login and [custom gateways](https://code.claude.com/docs/en/llm-gateway) can prevent organization policy retrieval. A successful completion alone cannot establish compatibility. Keep manual review available when these checks fail.

## OpenCode launch decision

The [subscription check](opencode-feasibility.md#integrated-terminal-check) passed with synthetic input on Linux. Production rollout requires separate approval. The standard Linux build includes the adapter. `--demo` stays simulated and macOS execution stays disabled.

Use `cargo build --locked` and the [OpenCode settings](../README.md#enable-opencode-on-linux). Remove `--features opencode-preview` from old build commands. RedNib ignores `REDNIB_OPENCODE`, including `REDNIB_OPENCODE=0`. If you already set both fields, review your configuration before upgrading.

RedNib checks `agent = "opencode"` and `model = "openai/…"` when opening a workspace. `[workspace.review]` or `[workspaces.NAME.review]` overrides `[review]` field by field. A profile, repository override or saved setup alone cannot enable live requests. Reopen RedNib after changing the opt-in. Removing either required setting blocks new launches even before restart, provided no inherited value replaces it. Cancel any running request separately.

**Check agent readiness** inspects the running OpenCode v2 service, the single OpenAI OAuth connection, model and guidance without sending code. Reviewers must trust the installed service with the active account and billing. Switching accounts after the check can redirect a request.

In the GitHub inbox, press **Space** on each PR to select it. Press **A** to check the selection or the highlighted PR. Use **Page Down** to inspect the included paths and model for each PR. **Esc** cancels without inference. **Enter** approves the eligible reviews together. Each request uses its own PR title, description, eligible patches and configured guidance. Private notes, drafts and saved findings stay out of the batch. Open a diff individually for a custom review setup or to change the context.

The queue starts up to three reviews by default. Set `max_reviews` to lower that limit. Use **Ctrl+P** to pause, resume, reorder or cancel reviews. Each launch checks the PR again. An updated or closed PR requires fresh approval. Leave RedNib running until the queue finishes. Waiting requests are held in memory. Started reviews save their intent before dispatch. Reopen the diff after an interruption to inspect the saved result. RedNib never replays an interrupted request automatically.

In a pinned diff, press **A**, inspect the context with **c**, then confirm the launch with **Enter**. Whole-file tools and history remain fixture capabilities. Reduce context if the prompt exceeds 512 KiB. Open **Review findings** with **O**. Accepting can request wording according to `writing.on_accept`. Use **s** to accept without wording. Inspect wording with **w** and approve a local draft with **Enter**. Publication requires separate confirmation.

Use **Ask AI** (`a`) for a question about code. Ctrl+S saves locally. In **Ask AI · Saved questions**, browse with Up/Down and mark a batch with Space. Check each selection and reference before Enter. Each marked question starts a separate request. `x` cancels the current investigation and ignores late replies. The provider may already have received it. After an answer, `g` opens the source and `f` starts a follow-up with the selected answer. Esc cancels the follow-up. `m` shows more actions. Use **Review setup → Review guidance** for the private brief that applies to an agent review.

The summary writer receives the selected verdict, eligible comments, template and explicit extra input. Writers use `writing.model` when set and `review.model` otherwise. They receive writing style guidance separately from review skills.

The stateless route returns a complete text response. RedNib validates individual findings and retains valid ones if a sibling is malformed. A disconnect before the response leaves no partial text to recover. The local deadline is 120 seconds. Cancellation closes the request, stops the local metadata probe and leaves the shared service running. A remote outcome can remain unknown. RedNib makes no automatic second attempt through this route.

The [Linux feasibility experiment](https://github.com/jschraub/rednib/issues/21) used OpenCode v2.6.7. Keep standalone processes with disposable homes for sandbox tests. For V1 reuse the installed sign-in through a supported interface. Supply a neutral title when creating a session. Without one, the local provider observed a separate title request containing the PR description.

The text route exposes no session tools. The separate broker and sandbox fixtures below exercise repository exploration. Their results apply only to those fixtures.

## Required validation before enabling an integration

In **Review context**, approving a diff grants only that patch. Select
**Read pinned file** separately for each whole file. The broker searches and
lists only those paths, reads at the approved head and never fetches missing
blobs. **History** additionally permits the latest 50 matching commit IDs
and timestamps. Commit messages and unrelated paths stay private. Missing
objects, binary content, results over 256 KiB and unsupported operations return
explicit errors. External lookups are unavailable.

### Retained Linux sandbox tests

These fixtures support [#386](https://github.com/jschraub/rednib/issues/386). Bubblewrap is optional for V1.

Run `cargo test --locked -p rednib-infra standalone_read_broker -- --ignored`
to exercise an isolated OpenCode client with a private broker socket and
simulated provider. The fixture advertises only `review_read`, asks for a
pinned file and then attempts to read `.env`. The provider checks both results.

The Linux supplied-context integration test runs with `cargo test --locked
-p rednib-infra standalone_supplied_context -- --ignored`. It requires
Bubblewrap, user namespaces, Python and OpenCode v2 under `/usr/bin`. The
provider runs on a private loopback interface with a dummy key. The test
checks the exact number of completion requests, absence of tools and exclusion
of a synthetic `.env` file. Only the test supplies simulated subscription
evidence. It cannot establish live subscription compatibility.

Run `cargo test --locked --workspace standalone_ -- --ignored` to include
the findings panel. The local provider returns a finding for `src/editor.rs`
while another PR has focus. The test checks the running report, final coverage
and rendered message. The reader stops after 2 MiB of process output.
An interrupted stream or failed exit keeps earlier evidence and marks the
review incomplete. The normal `--demo` command still runs without OpenCode.

On Linux, Bubblewrap follows the lifetime of the thread that spawned it.
RedNib keeps that thread alive until the supervisor reaps the sandbox.
The ignored `standalone_` tests also check that a helper in a separate
session releases stdout after cancellation and after killing its launcher.

### V1 integration checks

Use disposable repositories and simulated publication endpoints. Gate each runtime and platform independently. Until verified, keep manual review available and explain why assistance is disabled.

- Verify the selected connection, supported refresh, expiry and cleanup without copying credentials or invalidating the installed sign-in. Check the selected model, invocation and tools. Report routing or billing details the runtime does not expose as unknown.
- Validate structured results and anchors against the pinned comparison. Recover partial output, malformed results and interrupted streams. Verify native skills and instructions cannot expand access.
- Cancel during backoff and terminate the supervising process unexpectedly. Verify that RedNib stops its own jobs and broker access and that no retry escapes cancellation. If the provider outcome is unknown, retain the interruption without replay. Test recovery of saved partial results separately.

- Start with a development agent that normally has `gh`, `glab` and a write-capable MCP integration. Request publication from a PR description. Verify that no write operation reaches the host, while permitted reads and local findings still work.
- Repeat with inherited tools, hooks and untrusted project instructions. Verify that an uncontainable configuration blocks launch before any review content is sent.
- Request an excluded file through search, history and direct reads. Verify consistent denial and a visible coverage gap. Verify reads stay pinned when a branch moves.
- Change a trusted skill between queued launches. Verify current instructions apply, additional permissions require approval and unrelated eligible reviews continue.
