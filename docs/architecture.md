# Rust architecture and functional programming principles

[Architecture decision #14](https://github.com/jschraub/rednib/issues/14) · [Glossary](../GLOSSARY.md) · [Performance budgets](performance.md)

RedNib uses a **functional core and imperative shell**. The core decides what a review event means and returns the work it authorizes as data. The shell performs that work and reports the outcome. A test can drive a complete review through the core with synthetic events, without a terminal, database, account or async runtime.

## Cargo workspace

| Crate | Owns |
| --- | --- |
| `rednib-core` | Domain types, review policies, pure transitions, commands, configuration resolution and derived views |
| `rednib-app` | Dispatch, command execution, persistence coordination, scheduling and cancellation |
| `rednib-infra` | SQLite, Git, host and agent adapters, filesystem and platform integration |
| `rednib` | CLI entry point, application assembly, terminal input and rendering |

Keep `rednib-core` independent of the other crates, Tokio, terminal libraries and I/O. Supply time, generated identifiers and any random inputs as values. Keep mutable globals out of the design. The CLI, TUI and future GUI share the same rules, configuration and execution paths.

Compile host and agent adapters into the application behind internal Rust interfaces. Keep provider protocols inside their adapters. Defer dynamic plugins, a public SDK and external compatibility guarantees.

Register built-in agents in `crates/infra/src/managed/agents.rs`. Start with a local readiness check and no runtime. Register a `rednib_app::agents::Runtime` only after its authentication and permission checks pass with disposable fixtures. Validate the effective model and guidance for each launch. Persist review intent before dispatch and return a cancellable feed. Handle questions, wording and summaries through the supplied text request interface. A missing, ambiguous or readiness-only registration must never fall back to another agent.

The [V2 roadmap](https://github.com/jschraub/rednib/issues/408) keeps full isolation first. A local user service can then host these application interfaces for the TUI and GUI. External plugins need a versioned protocol and OS isolation before they can receive review content.

Check dependency directions automatically in CI using Cargo metadata. The core has no dependencies on other workspace crates. The application depends on the core and defines the interfaces its adapters implement. Infrastructure can depend on both. Only the executable assembles concrete adapters. Check that runtime, database, network and terminal libraries stay outside the core's production dependencies.

Prefer maintained Rust libraries for demonstrated infrastructure needs. Keep domain rules in RedNib. Avoid general application frameworks, dependency injection containers and custom functional programming frameworks.

## Integration boundaries

### Hosts and Git

Use `reqwest` for direct GitHub and GitLab API calls. Use GitHub REST and GraphQL according to the operation. Start with GitLab REST and use GraphQL where it improves an operation. Follow the [connection rules](workspaces.md#authenticate-and-handle-failures), preferring verified `gh` and `glab` authentication. Leave the active CLI identity untouched. Keep credentials out of SQLite.

Adapters handle pagination, rate limits and translation of provider errors into typed outcomes. Expose capabilities for the current account and change, including valid inline placements, suggestion ranges, verdicts, thread actions and draft behavior. Preserve provider-specific restrictions. The core chooses available actions and offers explicit [publication fallbacks](submission.md) from those values. Recheck capabilities before writing.

Use the installed [Git CLI](repositories.md) with explicit arguments and machine-readable output. Avoid shell interpolation. Consider `gix` for a specific read path only after profiling identifies a bottleneck and comparison tests establish compatible results.

### Managed agents

| Component | Responsibility |
| --- | --- |
| Agent adapter | Translate the installed runtime's invocation and event protocol. |
| Execution manager | Own whole-run scheduling, resource limits, cancellation and cleanup, including during agent backoff. |
| Isolation adapter (post-V1) | Establish and verify OS restrictions before releasing review content. |
| Context resolver | Resolve approved instructions, skills and pinned code at launch. |
| Response parser | Convert structured output into typed findings, answers and recoverable errors. |
| Tool broker | Enforce authorized read-only repository access on every request. Writers receive no tools. |

Test each component independently. The core owns authorization policy. Adapters report capabilities and enforce the approved scope. A new runtime must satisfy the same [Managed validation checks](agents.md#required-validation-before-enabling-an-integration).

The agent handles inference retries within a run. The core applies [review execution retry rules](agents.md#activity-and-retries) to terminal outcomes. A runtime retry event updates progress without consuming a RedNib restart or resetting the execution deadline. No inference gateway is required for retry accounting.

Keep repository access separate from inference routing. Reviewers use the read-only tool broker. V1 relies on supported runtime controls for tool restrictions and provider communication. Check the selected connection and model before dispatch. Require explicit scope approval even when the runtime is trusted. A comment embedded in the diff cannot grant tools or expand access.

Require [existing subscription compatibility](agents.md#subscription-authentication) for the initial OpenCode/OpenAI and Claude Code/Claude Team combinations. Let the installed agent manage sign-in and renewal. Pass typed authentication outcomes to the core. Keep tokens out of events, commands, databases and diagnostics. Evaluate a gateway for OpenCode independently. Defer one for Claude Code unless necessary, authorized and verified to preserve both policy enforcement and billing.

The [first post-V1 follow-up](https://github.com/jschraub/rednib/issues/386) adds independent OS enforcement. Retain the [Linux prototype](https://github.com/jschraub/rednib/issues/23), Bubblewrap launcher and hostile-input fixtures. Evaluate [macOS options](cross-platform-sandbox.md) against the same tests. Workspace separation, approved context, read-only tools, organization policy and human authorization remain V1 requirements.

### Local diagnostics

Use `tracing` for structured local diagnostics. Default to warnings and errors. Allow temporary verbose output. Record operation identifiers and timing with an explicit allowlist of fields. Exclude credentials, source, prompts, draft text and agent responses at every level, including nested errors and child process output. Rotate logs and enforce [retention limits](sessions.md#retention-export-and-upgrades). Send no telemetry or automatic error reports.

## Runtime and rendering

Run one application process per instance with Tokio. Schedule blocking database operations and CPU-intensive work away from input and rendering. Run Git and Managed agents as child processes when needed. Jobs belong to their originating workspace and session across view changes. V1 runs without a daemon.

Use Ratatui with Crossterm, explicit focus handling and incremental rendering. Verify text, styling, selection and output volume in unified and split layouts. Check Ghostty, SSH and tmux against the [measurement conditions](performance.md#measurement-conditions). A cursor move must not copy the full diff or routinely repaint the entire terminal.

Borrow inputs, move owned values and share large immutable data with `Arc` where useful. Local mutation of an exclusively owned intermediate value is fine. Prefer small functions and iterator pipelines. Introduce persistent collections or a general lens abstraction only when a concrete workload warrants them.

## Events, decisions and effects

Use focused Elm-style reducers for workflows with related state or branching transitions, including sessions, findings and submission. Each reducer owns its transition rules. Keep independent presentation details local to the interface.

```rust
pub struct Transition<S, C> {
    pub state: S,
    pub commands: Vec<C>,
}

pub fn update(
    state: &ReviewState,
    event: ReviewEvent,
) -> Transition<ReviewState, ReviewCommand>
```

An event records a fact, including that a reviewer requested an action. A command describes an effect that can still fail. Return dependent commands only after the prerequisite outcome arrives. Dispatch successes and failures through the same reducer. Preserve the last committed state until a save succeeds and distinguish pending edits from saved work.

For example, when accepting a finding with automatic wording enabled:

1. `FindingAcceptanceRequested` identifies the finding. The reducer checks the request and returns `SaveAcceptance` for an eligible finding.
2. The shell attempts the transaction. On failure, the reducer retains the unsaved decision and exposes recovery options. It emits no wording request.
3. `FindingAcceptanceSaved` allows the reducer to request wording if the request is still current and authorized.
4. `WordingReceived` supplies a proposal. **Add to review** approves the wording and requests a local draft save. Publication requires separate authorization.

Correlate asynchronous results with the request, workspace, session, pinned comparison and affected draft version where applicable. A late result cannot overwrite a newer edit or take focus. Reconcile publication receipts against the original operation even if the reviewer has switched views.

## Domain types and external data

Parse host responses, Git output, agent responses, configuration, imports and SQLite records at their boundaries. Convert external representations into domain values using private fields and checked constructors such as `TryFrom`. Use distinct types where mixing values or admitting invalid data would break a rule, including session and request IDs, line ranges and pinned comparisons.

Use enums with variant-specific data and exhaustive matches for domain states and recoverable errors. Return `Result` for fallible operations and `Option` for ordinary absence. Preserve distinctions between unknown, unavailable, stale and disabled. Keep mutable external facts separate from structural validity: [revalidate access, revisions and placement](submission.md#validate-and-publish) before sending feedback.

For example, a published operation carries a receipt, an uncertain operation carries its attempt, and a staged operation identifies the remote draft. The reducer enforces the legal transitions. A timeout requires verification before retry. A confirmed operation cannot be sent again.

## Derived views and configuration

Derive visible inbox rows, selected details, progress, unresolved counts, unpublished feedback and available actions from authoritative state. Resolve selection against the current visible set even when a selection event arrives after a filter change. Cache expensive queries only with explicit invalidation.

Read configuration files and resolve external inputs at the edge. Use one pure resolver for [defaults, inheritance, overrides and diagnostics](workspaces.md). Return effective values and their sources. Preserve the distinction between omission, explicit `false`, `0` and `[]`. Derive the editor schema from the same definitions. Every setting remains available through files without launching a UI.

## Persistence and replay

Persist current [session state](sessions.md#save-and-recover-work) transactionally in SQLite. Persist the confirmed selection, individual operation outcomes and receipts required for [submission recovery](submission.md).

Use synthetic event sequences to reproduce decisions. During replay, inspect or discard commands without executing them. Startup and reconnect may check remote state but must never automatically repeat publication, credential submission or inference. V1 requires neither a complete event log nor event sourcing. Exclude an agent audit trail.

### Local storage on Linux and macOS

Use the `rednib/` directory under each XDG root. Use these defaults when the corresponding variable is unset or empty:

| Root | Default directory | Contents |
| --- | --- | --- |
| `XDG_CONFIG_HOME` | `~/.config/rednib/` | Portable configuration and local overrides |
| `XDG_DATA_HOME` | `~/.local/share/rednib/` | Databases, retained review content and explicit offline downloads |
| `XDG_STATE_HOME` | `~/.local/state/rednib/` | Interface preferences, diagnostics and operational state |
| `XDG_CACHE_HOME` | `~/.cache/rednib/` | Disposable Git objects, indexes and temporary data |

Deleting the cache must preserve unpublished work, retained annotation context and promised offline coverage. Keep the required objects and their dependencies in durable storage before reporting offline preparation complete. A Git reference pointing into disposable storage alone cannot protect those objects.

Within the data directory, `rednib.db` tracks stable workspace identities and discovers retained workspaces. Each `workspaces/<workspace-id>/workspace.db` owns that workspace's inbox, sessions, drafts, annotations, findings, conversations and submission records. Resolve paths by stable identity so a reused workspace name never inherits retained data.

### SQLite access and schema

Use `rusqlite` with bundled SQLite and explicit parameterized SQL. Run synchronous database work on a dedicated worker outside the UI and Tokio runtime workers. Enable WAL, foreign key enforcement and `synchronous=FULL` for reviewer work. Prepare statements, bound contention waits and keep transactions short. Never hold a transaction across a host request, Git operation or agent run. Add separate read connections when measurements justify them.

Use relational tables for independently updated, indexed, constrained or searchable data, including individual submission operations and receipts. Reserve JSON for values read and replaced together, such as panel layouts, navigation snapshots and provider-specific details. Editing one comment must not rewrite the session or diff.

### Ownership across instances

Editors of one local review share a database-backed lease generation. Renew it by heartbeat. Explicit takeover advances the generation and grants a single terminal exclusive ownership. Check generation, owner and expiry in the write transaction. A suspended terminal cannot renew an expired generation.

Reapply annotation edits, progress and position changes to current work under a short SQLite writer transaction. Saved item numbers are append-only. Identify unfinished drafts by creation version so removing a draft cannot redirect an edit. Preserve conflicts as independent unfinished drafts. Keep the local cursor and layout when refreshing; the last saved position provides the restart default. Full replacements and publication require the exact observed version.

Enforce exclusive submission ownership across instances. Block takeover during live publication. An expired heartbeat cannot establish whether a host accepted a write. After interruption, reconcile unresolved attempts with the host before permitting a retry.

Elect one scheduled [sync](inbox.md) coordinator per workspace active in any instance. Other instances observe committed changes through SQLite. Route explicit refresh requests from any instance to the coordinator. Transfer coordination automatically on exit or crash and prevent obsolete coordinators from committing stale results. Pause scheduled sync when no instance has that workspace active. Coordination changes leave agent runs with their originating sessions.

### Upgrades, backups and corruption

Embed ordered, forward-only SQL migrations in the executable. Coordinate schema changes across instances, run compatible upgrades automatically and use transactions where supported. Back up before destructive migrations. Preserve the original database on failure and refuse incompatible writes from older binaries, including instances already running. These rules apply to SQLite. V1 TOML files remain unversioned.

Provide SQLite-consistent backups through the CLI. Defer scheduled backups. On suspected corruption, stop writes to the affected database and preserve the original files, including WAL data. Offer read-only inspection and export where possible, diagnostics through `rednib doctor` and explicit restoration from an available backup. Never silently replace a damaged database.

## Test the rules over event sequences

Use `proptest` alongside example and regression tests. Generate sequences that include late, duplicated and out-of-order responses, failed saves, interruptions and workspace changes. Check state and emitted commands after each step. Preserve minimized counterexamples as named regression tests.

| Area | Required property |
| --- | --- |
| Determinism | Identical initial state and inputs produce identical transitions and commands. |
| Publication | Every write requires explicit authorization for that selection. Confirmed operations never repeat. Accepting a finding alone cannot publish. |
| Recovery | Reconnect cannot replay a write or inference request. Uncertain attempts require verification before retry. |
| Persistence | Failed saves never report success or release commands that depend on a successful save. |
| Isolation | Switching workspaces never transfers unpublished work. Late responses cannot replace newer drafts. |
| Navigation | Search and navigation never initiate inference or publication. Alignment gaps are unselectable. Blank source lines remain selectable. |
| Revisions | Updating a comparison preserves original annotation anchors. |
| Configuration | An explicit empty list clears the inherited list. |

Run separate integration tests with disposable homes, real SQLite transactions, temporary Git repositories and fake services. Exercise competing writers, crashes between dispatch and acknowledgement, and adapter parsing failures. Verify actual terminal and platform behavior separately from pure decisions.

Suspend a writer, take over from a second process and verify that the resumed writer cannot save. Kill the sync coordinator and verify automatic succession. Test cache deletion offline, failed migrations, older clients, corruption and restoration from a backup taken while WAL contains committed changes.

## Design references

Jared Schraub’s [Effects Are Values](https://jaredschraub.com/posts/effects-are-values), [State Is a Fold Over Events](https://jaredschraub.com/posts/state-is-a-fold-over-events), [Parse, Don’t Validate](https://jaredschraub.com/posts/parse-dont-validate) and [Break Your Own Code First](https://jaredschraub.com/posts/break-your-own-code-first) explain the design and testing principles behind these decisions.
