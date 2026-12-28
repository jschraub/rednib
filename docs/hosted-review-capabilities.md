# Hosted review capabilities

Verified against the current GitHub REST and GitLab REST documentation on 2026-12-27. This is a capability map for RedNib's read-and-publish review workflow, not a merge workflow.

## Capability summary

| Capability | GitHub | GitLab |
| --- | --- | --- |
| Review queue | `GET /repos/{owner}/{repo}/pulls` lists PRs, with state filters and `requested_reviewers`/`requested_teams` in results. `GET /pulls/{pull_number}/requested_reviewers` gives the requested reviewers. Paginate (30 default, 100 max). | `GET /projects/{id}/merge_requests` supports filters including `state`, `scope`, `reviewer_id`, and pagination (20 default). A user-facing queue is assembled from these filters; there is no separate review-queue resource. |
| Diff retrieval | `GET /pulls/{pull_number}` with diff media type or `GET /pulls/{pull_number}/files`. The files endpoint returns at most 3,000 files, 30/page by default, 100/page max. | `GET /projects/{id}/merge_requests/{iid}/diffs` and `/versions` expose diffs with pagination. Diff-limit overflow can omit content: `collapsed` means fetchable on demand; `too_large` means unavailable. |
| Inline positions | Review comments use `path` plus current blob `line` and `side`; ranges use `start_line`/`start_side`. Legacy diff-relative `position` is closing down. Include the commit SHA. | A diff discussion's `position` carries base, start, and head SHAs, old/new paths, and old/new line. Use new line for additions, old line for deletions, both for context lines. |
| Threads | Review comments can be listed and replied to. REST replies must target a top-level comment; replies-to-replies are unsupported. GraphQL supports pending review threads and thread resolution. | Discussions API lists threads and creates/replies to MR discussions; diff discussions are anchored to a diff position. Discussion pagination defaults to 20. |
| Approval / change request | Create/submit a review with `APPROVE`, `REQUEST_CHANGES`, or `COMMENT`. Pending reviews can batch comments before submission. | Approval and unapproval endpoints exist. Approvals are available on Free, but required approval rules and detailed rule APIs are Premium/Ultimate. GitLab has no direct equivalent to GitHub's `REQUEST_CHANGES` review event; use a discussion/comment plus approval state. |

## Permissions and operational constraints

- **GitHub:** reading private PR data needs repository access and the token's `Pull requests: read` permission. Publishing review comments or reviews needs `Pull requests: write`; requesting reviewers also requires write permission. GitHub reviews are an explicit event (`APPROVE`, `REQUEST_CHANGES`, `COMMENT`) and can be submitted with a set of draft line comments. Posting notifies users and can trigger secondary rate limits. Standard API limits and pagination apply.
- **GitLab:** API requests require authentication for non-public data; token scopes and project role still apply. The review operations require an eligible reviewer/approver; project approval settings require Maintainer. GitLab documents API rate limits and returns `429` with `Retry-After`. Diff reads have server/instance diff limits; some recent diff-read throttles are feature-flagged and configurable, so clients must handle server-side omission and throttling rather than assume a fixed universal cap.
- **Staleness:** GitHub inline comments identify the reviewed commit; if a later commit changes the line, the comment can render outdated. Re-fetch the PR head and diff before publish and anchor comments to that SHA. GitLab diff notes require SHAs for base/start/head. GitLab approval accepts optional `sha`; mismatch returns `409`, including when the target-branch change alters the diff despite the same source HEAD. Re-fetch and ask for confirmation instead of silently rebasing a finding.
- **Partial publication:** GitHub's create-review endpoint groups submitted review comments with an event, but standalone comment endpoints publish separately; do not promise atomicity across multiple calls. GitLab 18.6+'s approval endpoint can publish pending draft notes first: failure to publish the review returns `500` and approval does not happen; an individual failed note can remain draft while approval continues; notes already published remain published if approval fails. Older GitLab versions do not document this combined behavior. Treat each provider response as authoritative and reconcile by reading back reviews/discussions/approval state.

## Primary sources

- GitHub [Pull requests REST API](https://docs.github.com/en/rest/pulls/pulls): listing, file pagination/3,000-file cap, diff media type.
- GitHub [Review requests REST API](https://docs.github.com/en/rest/pulls/review-requests): requested reviewers and permissions.
- GitHub [Pull request reviews REST API](https://docs.github.com/en/rest/pulls/reviews): review events, pending reviews, commit SHA and secondary limits.
- GitHub [Review comments REST API](https://docs.github.com/en/rest/pulls/comments): inline coordinates, comment permissions, replies and reply limitation.
- GitHub [GraphQL Pulls reference](https://docs.github.com/en/graphql/reference/pulls): review-thread mutations and thread operations.
- GitLab [Merge requests API](https://docs.gitlab.com/api/merge_requests/): queue filters, diff retrieval, diff limits and versions.
- GitLab [Discussions API](https://docs.gitlab.com/api/discussions/): MR discussions, diff positions, replies and pagination.
- GitLab [Merge request approvals API](https://docs.gitlab.com/api/merge_request_approvals/): tiers, eligibility, SHA conflict and `publish_review` partial behavior.
- GitLab [REST authentication](https://docs.gitlab.com/api/rest/authentication/): scope and rate-limit behavior.
