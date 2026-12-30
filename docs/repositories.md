# Repository access

[Decision history](https://github.com/jschraub/rednib/issues/8) · [Review sessions](sessions.md) · [Glossary](../GLOSSARY.md)

## From inbox to checkout

Inbox sync retrieves metadata. Opening a review shows the hosted diff as soon as it arrives. Report incomplete or truncated results. Preserve the pinned comparison, selection, scroll position and annotations while fetching more context in the background.

Reviewers can expand hunks, read full files and browse unchanged paths on either side of a comparison without an agent. Use provider APIs or read Git objects directly. Create a working directory only for tools that require files on disk.

Use the installed Git CLI through an internal interface. Without Git, keep host-backed browsing, conversations, drafting and submission available. Explain which operations need Git and which content the provider cannot supply.

## Ownership, discovery and transport

Use stable provider repository IDs where available. Preserve associations across verified renames. Confirm transfers that affect access or workspace boundaries.

Optionally discover development clones by matching remotes within configured directories and depth limits. Prefer verified explicit path mappings. Offer a choice when several clones match. Continue without a local source if none is selected.

Treat development clones as read-only. Leave branches, index, files, stash, Git configuration and worktree registrations untouched. Never run maintenance on them or use them as the default agent directory.

Maintain an independent Git cache per workspace and repository. Coordinate fetches and mutations across concurrent reviews and deduplicate object transfers. Reuse verified local objects when safe. The cache must survive moving, deleting or pruning the development clone. Avoid permanent alternates and hardlink dependencies.

Use [Git-aware transfers](https://github.com/jschraub/rednib/blob/6259d5b/docs/cache-seeding.md) on Linux and macOS. For a development clone, use Git transport with explicit ref selection and verify the pinned object IDs. Avoid Git's default local clone optimization. A matching remote alone does not authorize importing every object. Continue with the configured remote if the local source cannot supply the allowed comparison.

### Cache verification and reuse

Prepare new caches in RedNib-owned staging space. Verify the requested refs, pinned comparison, object integrity and independence before making the result available. Reject unexpected alternates and hardlinks. A filtered cache may omit promised objects. Distinguish those omissions from corruption and verify the requested offline coverage before reporting it ready. Do not hydrate all history just to validate an on-demand cache.

Run expensive checks and maintenance in the background. Keep the hosted diff and any previously verified cache usable. On cancellation, a moving source, missing packs or failed verification, discard only the failed candidate. Offer Git transfer again subject to download safeguards. Allow for lost block sharing and temporary space before a full repack.

The [cache experiment](https://github.com/jschraub/rednib/issues/17) found that Btrfs reflinks saved space until a full rewrite. Reserve pack cloning for a verified consistent source whose complete object set is authorized. A filesystem clone cannot establish either condition. Never copy a live development clone's Git directory. APFS remains unmeasured. Use the portable path until independent allocation, source removal, repack and fallback checks pass on that filesystem.

Support automatic transport selection, SSH, HTTPS and compatible provider credentials. Git transport authentication is independent of API authentication. Respect the reviewer's SSH and credential setup without changing it.

## Fetching and offline use

Choose a workspace default and override it per repository.

| Strategy | Behavior |
| --- | --- |
| `remote` | Use provider APIs exclusively. Explain unavailable operations before offering a strategy change. |
| `on-demand` (default) | Create a Git cache when an operation needs it. Prefer blobless partial clones where supported. |
| `prefetch` | Prepare eligible reviews proactively within storage and network limits. Select direct requests, team requests, active reviews, pins and followed changes independently. |
| `full` | Maintain a complete local repository cache. |

Confirm large downloads at a configurable threshold of 500 MB. Label estimates and unknown sizes. Warn before falling back to a large full clone if filtering is unavailable. Search pinned Git objects without checkout. Warn when a search would retrieve substantial missing content. Offer cached-only search and label incomplete results.

Support `rednib repo fetch <repository>`, `rednib repo fetch --workspace <name>` and `rednib repo status` with equivalent UI actions. Show strategy, clone type, last fetch and access, storage, worktrees, pinned revisions and offline reviews.

Let reviewers prepare metadata, conversations, the complete diff, both versions of changed files, either full tree, history and completed agent results for offline use. Show estimated additional storage and per-component status: available, downloading, intentionally excluded or unavailable. Include submodules and LFS objects in coverage reports. Offer to fetch missing content and tell reviewers and agents when context is incomplete.

Protect explicit offline selections from routine eviction until released. Pin acquired objects required by unfinished or paused sessions, unpublished annotations, pending investigations and incremental comparisons, even after a force push or branch deletion. [Explicit purge](sessions.md#reclaim-disk-space) releases those pins. Defer the normal, restricted and offline network mode selector beyond the initial release.

## Working directories and tools

Create detached worktrees at exact commits. Separate concurrent proposed changes. Prefer pinned object reads over checkout. When tools need files, share one verified clean checkout only within the same workspace and repository, at the same revision, with identical authorized paths, exclusions and checkout coverage. Enforce read-only access for every consumer and prevent modification or cleanup while in use. If enforcement is unavailable, use mediated reads or disable the affected tool. Keep the checkout outside [Managed OpenCode](agents.md).

Use independent native detached worktrees when independent directories or writable experiments are required. Linked worktrees have separate indexes but share Git objects and provide no security boundary. Staging an edit can leave objects in the common store after the worktree is removed. Keep writable experiments outside agent inputs. Consider independent per-file clones only as a storage optimization after verifying platform support, distinct worktree registrations, sibling isolation and safe cleanup. Fall back to native checkout on failure.

Initially support supplied context and read-only repository exploration. Defer isolated builds and tests. Suppress automatic hooks, environment activation, dependency installation, builds and untrusted agent instructions. Support sparse checkout, expansion on demand and conversion to a full checkout. Show omitted paths as outside the checkout scope.

Open configurable editors at the repository root or current line and terminals at the root. Separate writable experiments from agent inputs and label disposable checkouts. Offer browser links for the repository, proposed change and pinned file. Use native Git internally. A future explicit handoff can create a developer-owned checkout, optionally through Worktrunk, outside automatic cleanup.

Reuse verified clean worktrees with matching revision and access requirements. Retain inactive worktrees for 24 hours by default, subject to storage limits. Protect active reviewers, agents and external tools. Apply the [modified worktree and purge rules](sessions.md#reclaim-disk-space), including the reviewer's opt-in automatic discard preference. Expose list, inspect, open, keep, remove and clean actions through the UI and CLI, including `rednib worktree list`, `inspect` and `clean`.

## Unusual changes and incomplete content

| Situation | Expected behavior |
| --- | --- |
| Fork | Prefer provider-managed PR or MR references through the configured connection. Avoid requiring a separate contributor clone. Treat fork content as untrusted. |
| Deleted source branch or fork | Use retained objects and remaining host content. Identify missing revisions and incomplete comparisons. |
| Submodule | Show old and new revisions. Allow explicit inspection and retrieval. Leave initialization off by default. |
| Git LFS | Show pointer metadata and size. Fetch explicitly within download and storage limits. |
| Binary | Detect binary content, show metadata and offer explicit external viewing. Defer terminal image rendering and richer comparisons. |
| Generated, vendored, minified or lockfile content | Collapse by configurable rules with repository overrides. Keep accessible and unreviewed until marked. Configure agent inclusion separately. |
| File exceeds 5 MB or 50,000 lines | Warn at configurable thresholds. Offer a range, search, plain rendering, external opening or explicit full rendering. |
| Very large or truncated diff | Load file diffs and highlighting progressively. Support directory, file-type and generated-content filters. Allow cancellation and a local comparison when permitted. Never imply full coverage of omitted content. |
| Incompatible paths | Detect collisions such as `User.rs` and `user.rs` on a case-insensitive volume. Identify affected paths before checkout. Preserve object-based inspection and avoid overwriting or silently omitting files. |
| Sensitive paths | Warn and apply configurable exclusions before sending context to agents. Allow explicit overrides within local restrictions. Preserve manual access. Independent agent filesystem access needs separate enforcement. |

Show added, modified, deleted, renamed, copied, executable-mode, file-type, symbolic link and submodule changes where detectable. Allow inspection of original and resulting files independently. Support temporary and saved options for context lines, word highlighting, rename detection, collapsing unchanged sections and ignoring whitespace, trailing whitespace or blank lines. Leave whitespace filtering off by default and show active filters.

## Recovery

Offer `rednib repo verify <repository>`, `rednib repo repair <repository>` and `rednib repo rebuild <repository>`. Diagnose missing objects, interrupted fetches and corruption. Try targeted repair first. Preserve sessions, annotations and recoverable pinned revisions during rebuild. Confine recovery to RedNib-owned data. [Loss of remote access](sessions.md#access-and-local-ownership) leaves local data intact.
