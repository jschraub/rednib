# Throwaway keyboard review prototype

Can a reviewer follow a conversation, explore unchanged code and submit feedback without losing their place? Compare the tree with bottom details, a focused diff and a right dock in the same review.

From the repository root, run `sh prototype-keyboard/run --setup`. Omit `--setup` to start in the inbox. Requires a Unix terminal, `stty` and `rustc`. The launcher compiles into a temporary directory. All data is synthetic and in memory. No network, accounts, inference or publication. Quitting clears all work.

## Walkthrough

1. Move through the inbox to preview each change. `i` hides or restores the preview. Open with Enter. Use `d` to toggle the discussion. Search the command palette for layout (`Ctrl+L`) or theme (`Ctrl+T`). Try widths of 64 and 140 columns. Below 100 columns the file picker opens separately. Right docking needs 110 columns.
2. At line 10 hold Shift and press Down to select lines 10–11. Shift+Up shrinks or reverses the selection. Release Shift to comment on the range. Moving up or down without Shift clears it. The Vim preset also supports `v` for visual selection. Press `x` to toggle the nearest block of unchanged lines, or click a folded block. `Ctrl+X` expands or collapses all context in the current diff, keeping selected lines visible. Press Left to focus Files. Right returns to the current code without opening the highlighted file. Use Enter to open the highlighted file, then `b` to return to the selected range.
3. Press `c` for a comment, `a` for a local AI question or `n` for a private note. Type in the box beneath the last selected line. Open `Ctrl+P`, search for `theme`, then cancel with Escape. Escape again leaves the editor. Use the same shortcut on the same selection to resume. Tab changes the destination of the current text. `Ctrl+S` saves the range and ends selection. Repeat on unchanged code to try `Ctrl+G` for a general comment.
4. Press `s`. Inspect the outgoing text. Use `m` for a summary and Escape to return. Pick `1`, `2` or `3` for the verdict. `Ctrl+Y` confirms the simulation. Press Enter for the inbox. `Ctrl+C` then `y` quits.

`?` opens contextual commands outside editors. Use `Ctrl+P` anywhere. Click actions, drag over code, or scroll with the mouse. Try `--vim` for j/k, `--enhanced` for Nerd Font and Powerline, `--rednib` for ink colors, `--no-mouse` for native selection or `NO_COLOR=1` for monochrome. Edit `keys.conf` before launch to remap individual review keys.

Code selection uses whole lines. Right has no action in the diff. Press `x` to toggle nearby context. Tab or `e` opens Files.

`Ctrl+F` searches the current file, `Ctrl+Alt+F` searches all changed files, and `Ctrl+Shift+F` searches the entire pinned tree. Use `Shift+F` from code if Ghostty captures `Ctrl+Shift+F`. The command palette also offers each scope. Tab or click the scope to cycle without losing the query. Searches include folded context. Up and Down cycle through matching lines. Enter accepts a jump, `b` goes back, and Escape cancels with the original selection intact. Try `disabled` to find a match only in unchanged code. `Ctrl+X` remains available through the command palette and its shortcut.

This experiment uses append/backspace editing, sample keyword highlighting and a fixed discussion. It simulates anchor eligibility. Deleted lines are display-only. The three inbox entries share fixtures. The command list searches by substring. File overrides have no conflict checks. Terminal cell widths, input protocols, resizing and font rendering need real terminal feedback.
