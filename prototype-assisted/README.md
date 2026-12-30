# Assisted review walkthrough

This disposable experiment for [#13](https://github.com/jschraub/rednib/issues/13) tests whether reviewers can keep their place while findings arrive and decide which suggestions become public drafts. See the [production interaction specification](https://github.com/jschraub/rednib/blob/main/docs/interaction.md) for the resulting decisions.

From the repository root, run `sh prototype-assisted/run --enhanced`. Requires a Unix terminal, `stty` and `rustc`. The launcher compiles into a temporary directory. All data is synthetic and in memory. No network, accounts, inference or publication. Quitting clears all work.

## Assisted review

1. In the inbox, press `*` for all five or Space to select individual rows. Press uppercase `R` to preview. Two entries explain why they will be skipped. Tab switches between Standard and Quick. Leave Standard selected. Enter starts three reviews.
2. Press Down and Enter to open #339. Keep moving through the code or start a draft. Findings arrive at two and four seconds. #342 and #336 take 24 and 36 seconds. Neither moves the selection. Use `o` for findings and `x` inside that panel to interrupt an active run. `R` resumes the simulation.
3. In Findings, press `a` to accept the first concern. Wait for wording. Enter adds one local draft. Alternatively, `e` opens the wording editor and Ctrl+S adds the edited draft. Escape discards wording edits. Try **Advance after accepting** via Ctrl+P before accepting to move on immediately. Up returns to the previous finding.
4. Press Down and `i` to ask a follow-up. Ctrl+G asks now and shows the answer beneath the line. Escape returns to the finding. Ctrl+S saves a question for later. From code, Shift+Down selects a range and `a` opens the same editor. `Q` opens questions, Up/Down switches questions and Enter runs saved questions together. Starting a broader review includes previously saved questions. Asking now during a run starts a separate answer.
5. Escape closes a panel. From code, `s` shows the outgoing review. Check that only approved and manually created public drafts appear. Pick a verdict and use Ctrl+Y to simulate submission. Return to the inbox and inspect the other changes. Ctrl+C then `y` exits.

Answers are canned by file and cannot interpret your question. Each eligible change has one simulated review, with two findings for Standard or one for Quick. Stopping preserves received findings. Resuming restarts the timer. Display preferences last until exit.

In the diff, `R` opens an inline confirmation for the current change. Enter starts the simulated AI review. Shortcuts stay at the bottom of the focused pane as the selection moves. Annotations and editors keep their controls inline. Ctrl+P lists the rest. Search for `footer` to hide or restore the hints.

Press Enter on any line covered by a private note, review draft, unfinished annotation, question, finding or published discussion. When multiple types share the line, click a tab or use Left and Right to switch types. Up and Down cycle through items of the current type. Both axes wrap around. Unfinished text stays with its destination. Switching types remembers your place until Escape returns to code and restores pane navigation. PgUp and PgDn scroll long notes, drafts and discussions.

Press `e` to resume unfinished text or edit a saved note, draft or question. Ctrl+S updates a note or draft in place without changing its destination. Escape cancels edits to saved items. Press `i` to ask a follow-up on an existing answer or open finding. Ctrl+G asks now. Ctrl+S saves for later. Enter on a saved question opened from the line asks just that question. Use `Q` from code for the full list and batch action.

## Manual review

1. Move through the inbox to preview each change. `i` hides or restores the preview. Open with Enter. Use `d` to toggle the discussion. Search the command palette for layout (`Ctrl+L`) or theme (`Ctrl+T`). Try widths of 64 and 140 columns. Below 100 columns the file picker opens separately. Right docking needs 110 columns.
2. At line 10 hold Shift and press Down to select lines 10–11. Shift+Up shrinks or reverses the selection. Release Shift to comment on the range. Moving up or down without Shift clears it. The Vim preset also supports `v` for visual selection. Press `x` to toggle the nearest block of unchanged lines, or click a folded block. `Ctrl+X` expands or collapses all context in the current diff, keeping selected lines visible. Press Left to focus Files. Right returns to the current code without opening the highlighted file. Use Enter to open the highlighted file, then `b` to return to the selected range.
3. Press `c` for a comment, `a` for a local AI question or `n` for a private note. Type in the box beneath the last selected line. Open `Ctrl+P`, search for `theme`, then cancel with Escape. Escape again leaves the editor. Use the same shortcut on the same selection to resume. Tab changes the destination of the current text. `Ctrl+S` saves the range and ends selection. Repeat on unchanged code to try `Ctrl+G` for a general comment.
4. Press `s`. Inspect the outgoing text. Use `m` for a summary and Escape to return. Pick `1`, `2` or `3` for the verdict. `Ctrl+Y` confirms the simulation. Press Enter for the inbox. `Ctrl+C` then `y` quits.

`?` opens contextual commands outside editors. Use `Ctrl+P` anywhere. Click actions, drag over code, or scroll with the mouse. Try `--vim` for j/k, `--enhanced` for Nerd Font and Powerline, `--rednib` for ink colors, `--no-mouse` for native selection or `NO_COLOR=1` for monochrome. Edit `keys.conf` before launch to remap individual review keys.

Code selection uses whole lines. In unified view, Left opens Files. In split view, Left and Right move one pane at a time: Files ↔ Before ↔ After. Before skips gaps left by additions. Left lands on the nearest visible Before line. Right returns to the original After selection unless you moved the cursor in Before. Annotate in After. Tab or `e` jumps directly to Files.

Use `Q` or `o` from code to browse questions or findings across the review.

The detail box stays on the selected line as you switch tabs. The other items in that type appear immediately below it, followed by the remaining groups in tab order. Notes are amber, drafts red, questions blue, findings violet and discussions green. Brackets identify the active tab in every theme.

Press uppercase `D` in code or findings to switch between unified and side-by-side views, or launch with `--split`. The synthetic Before and After columns scroll together. Selection and drafts target After. Below 135 columns the file picker opens separately in split mode. Below 80 columns the diff temporarily returns to unified. Unchanged files always use a single column.

`Ctrl+F` searches the current file, `Ctrl+Alt+F` searches all changed files, and `Ctrl+Shift+F` searches the entire pinned tree. Use `Shift+F` from code if Ghostty captures `Ctrl+Shift+F`. The command palette also offers each scope. Tab or click the scope to cycle without losing the query. Searches include folded context. Up and Down cycle through matching lines. Enter accepts a jump, `b` goes back, and Escape cancels with the original selection intact. Try `disabled` to find a match only in unchanged code. `Ctrl+X` remains available through the command palette and its shortcut.

## Prototype limits

Before supports navigation only. The production design allows selecting real lines and ranges on either revision for questions, notes and drafts. The experiment simulates inline eligibility and shows one fixed discussion. Replies, resolution and live host validation remain untested.

This experiment uses append/backspace editing and sample keyword highlighting. Inbox entries share fixtures. The command list searches by substring. File overrides have no conflict checks. Terminal cell widths, input protocols, resizing and font rendering need real terminal feedback.
