---
name: rednib-screenshots
description: Capture repeatable PNGs of RedNib's terminal UI on request, for visual regressions, or when reviewers need to see a visual change in the application.
---

For PRs, capture and attach screenshots only when seeing the change helps
reviewers evaluate RedNib's appearance. Show only affected views. Skip
screenshots for documentation, tests, tooling and internal changes that
leave the UI unchanged. Use test or command output for those PRs.

Run from the repository root on Linux. Use a trusted build and synthetic
`--demo` data only. The harness starts the actual executable in a 120×36
pseudoterminal with a disposable home and renders its output at 1200×720.
It uses a fixed palette and DejaVu Sans Mono. Label these as demo terminal
captures. Ghostty font rendering and SSH behavior need separate verification.

## Capture the current checkout

Use Python 3 with Pillow and the four DejaVu Sans Mono faces (regular,
bold, oblique and bold oblique). If dependencies are missing, report which
ones and ask before installing anything.

```sh
cargo build --locked
python3 -m unittest discover -s checks -p test_screenshots.py
python3 checks/screenshots.py --verify
```

Inspect the PNGs in `target/screenshots/`. `--verify` requires two independent
runs to produce identical pixels. The views are `inbox`, `commands`,
`selection`, `batch`, `results`, `diff`, `finding`, `split` and `assessment`.

## Compare a PR

Check the PR's actual base and head. For stacked PRs use the immediate
parent. Verify the current checkout matches the head and has no unrelated
edits. Build the base in a disposable detached worktree. Use the **same**
capture script, fonts and interpreter for both executables.

```sh
base=$(gh pr view --json baseRefOid --jq .baseRefOid)
git fetch origin "$base"
scratch=$(mktemp -d)
git worktree add --detach "$scratch/base" "$base"
cargo build --locked --manifest-path "$scratch/base/Cargo.toml" --target-dir "$scratch/build"
cargo build --locked
python3 checks/screenshots.py --verify --before "$scratch/build/debug/rednib" --out target/screenshots/pr
git worktree remove "$scratch/base"
```

Clean up the temporary build directory you created, including after failure.
The command lists changed screens. Inspect the corresponding `before/` and
`after/` PNGs side by side. If the change is missing, extend `capture()` in
`checks/screenshots.py` with the relevant keys and a screen-specific assertion.
Wait for visible state using complete frames. For a new view, capture the
old entry point and new destination separately. Never reuse stale output
after a failed capture.

## Attach screenshots to a PR comment

Inspect titles, snippets, clipping, focus and alignment. Check that all data
is synthetic. Keep PNGs under `target/`, out of Git and out of the PR body.
Attach only the affected views. For example, from the PR head branch:

```sh
pr=$(gh pr view --json number --jq .number)
gh pr comment "$pr" \
  --attach ./target/screenshots/pr/before/diff.png \
  --attach ./target/screenshots/pr/after/diff.png \
  --body '<!-- rednib-screenshots -->
### Unified diff

**Before**

![Unified diff before](./target/screenshots/pr/before/diff.png)

**After**

![Unified diff after](./target/screenshots/pr/after/diff.png)'
```

Use the same paths in Markdown and `--attach`. GitHub CLI replaces each path
with an uploaded asset URL. For several views, use one `<details>` section
per pair with blank lines around the Markdown. To refresh, use `--edit-last`
only after verifying the last comment by the signed-in user contains the
`<!-- rednib-screenshots -->` marker. Preserve unrelated comments.

Open the returned comment URL. Verify each image renders and the labels
match its revision. If upload fails, check for a partial comment before
retrying. Report attachment problems and give the reproduction command.
Never publish to an external image host or commit PNGs as a fallback.
