# Walk through a first review

Pick a change, leave a private note and a review draft, then check what would reach the author. You can stop there. Nothing in this walkthrough requires an agent or a host write.

The examples use `./target/debug/rednib` after `cargo build --locked` in the RedNib source directory. Substitute the path to your executable if you built it elsewhere. Keys assume the Standard preset. Press Ctrl+P or click **Commands** to search by action name.

## Open one change

For a practice run, use the synthetic inbox:

```sh
./target/debug/rednib --demo
```

For a real review, choose one command below. Replace the example URL and `sam` with the change and your login. Run it on the machine where `gh` or `glab` is signed in. Over SSH, that means the remote machine.

```sh
./target/debug/rednib open https://github.com/studio/editor/pull/42 --github sam
./target/debug/rednib open https://gitlab.com/studio/tools/editor/-/merge_requests/41 --gitlab sam
```

`open` selects one change temporarily. `follow` also saves it for future refreshes. If you use [named workspaces](workspaces.md), add `--workspace NAME` and keep using that workspace when you resume.

Press Enter on the highlighted change. On a connected review, press `i` to check the description, revision IDs and patch coverage. Esc returns to the diff. An omitted patch means you still have code to inspect.

## Leave two kinds of feedback

1. Press `e` to focus **Files**. Choose a file with the arrows and press Enter. Press `D` to switch between unified and split views. Below 80 columns the view stays unified.
2. On a changed line, press `n`. Type `Check the example against a clean configuration.` and press Ctrl+S. This is a private note.
3. Stay on that line or choose another. Use Shift+Down to extend the selection if you want a range. Press `c`, type `Which account does this command use?` and press Ctrl+S. This is a local draft intended for the author.
4. Press Enter on a marked line to read the saved text. Esc returns to the code. Use **All annotations** to find either item after switching files.

Check the destination in the editor before saving. Tab changes it. Esc keeps unfinished text; Ctrl+D cancels the edit. If you left the editor with Esc, choose **Resume unfinished text**.

Opening the diff alone creates no review. The first annotation starts one. Use **Start local review** if you want to save your place before writing.

## Check the outgoing review

On a connected change, press Shift+P in the **diff** to open **Submit review**. In the inbox the same key pins a change. Wait for discussions to refresh, then use Ctrl+P inside the preview:

1. Choose **Comment only**. Use this verdict when reviewing your own GitHub PR.
2. Choose **Edit summary**, enter a summary and press Enter.
3. Check the account, repository, change number and revision. Find the draft question in the outgoing feedback. The private note should be absent.
4. Find the number beside **Items** above the question. Choose **Exclude item** and enter that number (`2` if the note and draft were your first two items). Check that the question disappears from the outgoing feedback. Use **Include item** with the same number to put it back.

**Press Esc to leave the preview. F8 can publish the displayed actions.** If you already confirmed and lost the connection, check [publication receipts](submission.md#recover-without-duplicating-feedback) before retrying.

In the demo, skip the connected preview. Use the local export below to check the same privacy boundary.

## Quit and check your work

Press `q` from the diff. List your sessions, then replace `1` below with the **local review ID** from that list. The PR or MR number identifies the change on the host.

```sh
./target/debug/rednib sessions
./target/debug/rednib export 1
./target/debug/rednib resume 1
```

The default export prints the draft and omits the private note. `resume` opens the saved comparison locally. To refresh discussions or prepare a submission, reconnect with the original URL and account.

## When the author pushes again

The open comparison stays pinned. On GitHub, choose **Check new revisions**, then **Preview latest revision**. Press Esc to return. **Preview revision impact** shows what an update would change. Choose **Update review revision** only when ready to move your work forward. A changed target requires **Retarget review**.

For a later round, **Changes since last completed review** compares the previous completed head with the current pinned head. If the history diverged, review the pinned diff instead. For changes that build on each other, see [Review a stack](../README.md#review-a-stack).
