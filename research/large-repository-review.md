# Reviewing pinned revisions in large repositories

**Recommendation:** make provider-hosted diffs the first view. They require no checkout or local object transfer and are the cheapest path to an initial review. Fetch the exact PR/MR base and head objects only when a reviewer needs local context, search, or agent analysis. Keep one shared Git object store and create disposable linked worktrees for pinned revisions. Offer partial clone and sparse checkout as opt-in scale controls; neither replaces a worktree when tools need files on disk.

| Strategy | Disk and setup | Hooks and isolation | Best use |
|---|---|---|---|
| Provider diff (GitHub/GitLab) | Near-zero local cost; no clone. Provider limits and renderers apply. | No local checkout or Git hooks; provider content remains untrusted input. | Default first-pass inspection, small or isolated changes. |
| Cached Git objects, no checkout | Objects are shared across reviews in one repo; no working-tree copy. `git show`/`git diff` can read a pinned commit if its objects exist. | Does not execute checkout hooks. Do not assume a downloaded patch is a complete local repository. | Review metadata, changed paths, and targeted blobs without materializing a tree. |
| Detached linked worktree | Shares the object database; costs roughly one checkout of files per active worktree, plus generated outputs. `git worktree add --detach PATH COMMIT`; remove with `git worktree remove PATH`. | Checkout invokes Git's `post-checkout` hook. Treat repository hooks and build/test scripts as untrusted; disable or gate execution for untrusted forks. A worktree shares repository config and refs, so it is not a security boundary. | Exact, reproducible local inspection and agent/tool access to files. |
| Partial clone (`--filter=blob:none`) | Downloads commits/trees first and fetches file blobs on demand. Saves initial network and disk when most blobs are not needed; repeated demand fetches require a reachable promisor remote. | Same checkout and hook risks once files are materialized. | Large history/blob sets when review touches a small portion. |
| Sparse checkout | Reduces working-tree files, not necessarily the object database by itself. Paired with partial clone, it can avoid downloading out-of-cone blobs. | Same hooks as checkout; omitted paths can surprise tools and commands. | Monorepos where the changed files and dependencies fit known path cones. |
| Full separate clone per revision | Highest disk and transfer cost; can duplicate the whole object store and checked-out tree. | Stronger filesystem separation, but hooks/scripts are still untrusted when executed. | Only where separate credentials, object stores, or hard isolation are required. |

### Operational choices

- Pin both sides of the review (base and head SHAs), and compute the local diff against the merge base to match GitHub's three-dot PR comparison. Do not rely on a moving branch name after review starts.
- GitHub's REST compare endpoint returns at most 300 changed files in the comparison; GitHub's rendered diff limits are 20,000 loadable lines or 1 MB total, 20,000 lines or 500 KB per file, and 300 files. When a provider view truncates, fetch locally rather than silently treating it as complete.
- Use one clone/object cache per repository, then short-lived detached worktrees. This avoids duplicating objects while preserving an exact snapshot. Clean up with Git's worktree command, not recursive deletion; stale metadata can be pruned with `git worktree prune`.
- Fork safety: fetch the fork's advertised commit into the trusted repo, but do not run its hooks, package scripts, tests, or agent-proposed commands by default. A detached worktree protects branch state, not the host. For execution, use a disposable sandbox with no secrets and restricted network/filesystem access.
- Linux and macOS use the same Git worktree, sparse-checkout, and partial-clone model. Worktrunk is an optional UX layer, not required for this workflow. It supports worktree create/switch/remove and lifecycle hooks; project hooks require approval on first run, and `--no-hooks` is available. Keep it opt-in, pin/version-check it, and do not interpret its approval prompt as a sandbox.

### Primary documentation

- Git: [worktree](https://git-scm.com/docs/git-worktree), [partial clone](https://git-scm.com/docs/partial-clone), [clone filters](https://git-scm.com/docs/git-clone), [sparse checkout](https://git-scm.com/docs/git-sparse-checkout), [hooks](https://git-scm.com/docs/githooks).
- GitHub: [PR branch comparisons](https://docs.github.com/en/pull-requests/reference/branches#three-dot-and-two-dot-git-diff-comparisons), [compare commits API and large comparisons](https://docs.github.com/en/rest/commits/commits#compare-two-commits), [diff limits](https://docs.github.com/en/repositories/creating-and-managing-repositories/repository-limits#diff-limits).
- Worktrunk: [worktree management](https://worktrunk.dev/), [hook security and lifecycle](https://worktrunk.dev/hook/), [FAQ cleanup behavior](https://worktrunk.dev/faq/#worktree-removal).
