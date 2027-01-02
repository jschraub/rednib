# V1 scope and implementation milestones

[Release planning #15](https://github.com/jschraub/rednib/issues/15) · [Wayfinder map](https://github.com/jschraub/rednib/issues/1)

V1 covers complete manual review on GitHub.com and GitLab.com, OpenCode with OpenAI, and Claude Code with Claude Team. Support Linux and macOS. Keep host and agent selection independent. Apply the [performance budgets](performance.md), [session recovery rules](sessions.md) and [publication safeguards](submission.md) throughout. Defer direct standalone Codex integration and additional providers beyond V1.

## Development checkpoints

Develop on CachyOS and run from the checkout. Keep `main` usable. Track progress through implementation tickets and internal milestones. Skip release tags, release notes and distribution work until the first installable candidate is needed for hands-on macOS verification.

| Milestone | Reviewer outcome |
| --- | --- |
| M1 | Navigate a synthetic inbox and diff in a working TUI using the [shared functional core](architecture.md). |
| M2 | Authenticate with GitHub, discover proposed changes and use the inbox. |
| M3 | Navigate diffs, explore pinned repository content and search. |
| M4 | Annotate a review and recover saved sessions and drafts. |
| M5 | Follow conversations and submit a manual GitHub review with recovery from interrupted publication. Begin daily use on Linux. |
| M6 | Review with Managed OpenCode assistance on Linux. |
| M7 | Complete the same manual workflow through the GitLab adapter using disposable fixtures. |
| M8 | Exercise Claude Code integration and failure handling on Linux with simulated services. |
| M9 | Verify Linux performance, reliability and interaction quality before packaging. |
| M10 | Install the first release candidate on macOS, verify upgrades and validate platform behavior and integrations. |

## Acceptance through V1

Give each implementation ticket observable acceptance criteria, relevant failure scenarios, automated checks and any remaining manual checks. Make the outcome independently demonstrable where practical. Advance when the milestone's criteria pass, without a separate sign-off. Raise unresolved decisions, scope changes and material failures with the maintainer. Consequential operations and publishing V1 require explicit approval. Revisit formal process after V1 only if warranted.

| When | Verification |
| --- | --- |
| Every push | Check formatting, deny Clippy warnings, run unit, property and integration tests, check crate boundaries and compile on Linux and macOS. |
| Dependency changes and scheduled checks | Check dependencies for known vulnerabilities. |
| Relevant milestones and before V1 | Run the full [performance benchmarks](performance.md). Investigate regressions as they appear. |

Keep routine checks fast. Use coverage reports to find missing tests for domain decisions, invariants, recovery paths and external boundaries. Require evidence for those behaviors without a fixed coverage percentage.

Use RedNib for its own development reviews from M5 and for assisted reviews from M6. Record friction and missing capabilities as tickets. Decide explicitly whether each belongs in V1.

### Terminal acceptance

Combine automated pseudo-terminal tests with hands-on checks in Ghostty locally and over SSH, including tmux. Exercise standard and Vim presets, mouse input, narrow through wide layouts, resizing, focus retention and enhanced and fallback rendering. Check keyboard reachability, visible focus, meaningful labels, non-color cues, contrast and reduced motion. Record accessibility gaps and reserve subjective interaction decisions for maintainer review. Defer full assistive technology validation beyond V1.

### Release blockers

Block V1 on any unresolved loss or corruption of reviewer work, unauthorized publication or inference, credential exposure, isolation failure, duplicate or incorrectly anchored feedback, broken required workflow, performance budget violation or failed required platform or integration check. Minor cosmetic issues and explicitly deferred capabilities can remain open.

Proceed with routine implementation decisions. When complexity threatens a milestone or changes the architecture materially, investigate the cause, compare simpler alternatives and bring the trade-offs to the maintainer. Require agreement before changing V1 scope. Track deferred work separately.

## V1 compatibility

CachyOS x86_64 is the primary Linux target. Support Arch Linux x86_64 and macOS on Apple Silicon. Offer best-effort compatibility on other modern Linux distributions. Defer Intel Macs, Windows, WSL and self-hosted GitHub and GitLab instances.

| Host | OpenCode | Claude Code |
| --- | --- | --- |
| GitHub.com | Primary | Supported |
| GitLab.com | Supported | Primary |

Require authorized live end-to-end verification of GitHub with OpenCode and OpenAI on CachyOS, and GitLab with Claude Code and Claude Team on macOS. Test the other two pairings through shared integration scenarios and authorized live checks where available. Apply Managed execution requirements independently of the host pairing.

Target current stable Git, OpenCode, Claude Code, `gh` and `glab`. Document minimum verified versions and detect required capabilities at runtime. Explain incompatible capabilities and how to restore them. Disable only the affected functionality.

### Fallbacks

| Unavailable capability | Required behavior |
| --- | --- |
| Reflinks | Use portable Git operations. |
| Safe shared checkout | Use independent worktrees or mediated reads within the authorized scope. |
| Enhanced terminal features | Use standard rendering. |
| Required native skill | Explain the incompatibility and block affected runs. |
| Managed isolation | Disable affected assistance and preserve manual review. |
| Git | Keep host-backed review available and explain limits on repository operations. |

An unavailable optimization can ship with a verified fallback that preserves the required workflow. A failed primary integration blocks V1 even when manual review works. Changing that requirement requires an explicit scope decision.

## Platform verification

Isolate platform-specific behavior behind adapters from M1. Run automated macOS tests in CI where practical alongside the required build. Keep hands-on development on Linux through M9. Use synthetic data, simulated APIs and disposable repositories for GitLab and Claude Code development. Keep employer accounts, subscriptions and repositories out of development and CI.

Reserve hands-on macOS testing, Apple-specific isolation, APFS optimization checks and authorized workplace integration validation for M10. Retain the [portable Git path](repositories.md) when an optimization remains unverified. Require the [Managed execution checks](agents.md#required-validation-before-enabling-an-integration) independently for each runtime and platform. Keep manual review available when assistance is disabled.

## Packaging and distribution

Before M10, investigate macOS signing, notarization and employer installation restrictions. Defer the Apple Developer Program membership decision until the requirements are known. Verify an installation path that respects organizational security controls.

Start packaging at M10. Publish `.tar.gz` archives for Linux x86_64 and macOS Apple Silicon through GitHub Releases. Include the single executable and MIT license in each archive and publish checksums alongside them. Require an AUR package for CachyOS and Arch, a Homebrew tap for macOS and documented Cargo source builds by V1. Offer the Linux archive to other distributions. Defer additional architectures, crates.io publication, Nix, Debian and RPM packages.

Bundle SQLite, migrations, default themes, keybindings and other built-in resources in the executable. Keep Git, authentication CLIs, agents and platform isolation tools external. `rednib doctor` identifies missing dependencies and explains which capabilities they affect. Include build information in `rednib --version`. Use package managers or manual binary replacement for upgrades. Omit an in-app updater.

## First run and documentation

Follow the [workspace setup rules](workspaces.md). Detect installed tools and authenticated accounts, offer the default workspace and explain unavailable capabilities when relevant. Allow immediate use without a configuration file where possible. Keep `rednib init` optional and skip onboarding when configuration exists. Require no tutorial or setup wizard.

Ship repository documentation covering installation and quick start, manual review, assisted setup, configuration examples and reference, keyboard and mouse controls, security and privacy including agent isolation, troubleshooting and recovery, and contributor setup and architecture. Defer a dedicated documentation website.

## V1 completion

Before requesting publication approval, verify every required reviewer scenario, both primary live integrations, performance budgets, security and recovery checks, and installation and upgrades on supported platforms. Confirm the documentation is complete and no release blockers remain. Publish only after explicit maintainer approval.
