# Visual design and terminal interaction

[Decision history](https://github.com/jschraub/rednib/issues/19) · [Everyday workflows](experience.md) · [Review sessions](sessions.md)

## The two pens

Center a red fountain pen nib between curly braces. The nib represents the reviewer at the center of the code. Keep the wordmark red. Use original artwork independent of installed fonts.

| Ink | Meaning |
| --- | --- |
| Red | Reviewer drafts, including unpublished replies |
| Blue | AI questions, answers and proposed wording |
| Violet | Findings |
| Amber | Private notes |
| Green | Published discussions, with names and roles on individual messages |
| Rose | Interface accent for shortcuts, headings and navigation |

Use ink on labels, icons and margins. Keep body text neutral by default. Show destination and publication status in words. Accepting a finding leaves proposed wording blue. **Add to review** turns that wording into a red reviewer-owned draft. Keep brand, authorship, diff, focus, error and blocking colors independently configurable.

Inherit the terminal palette and background by default. Offer RedNib light and dark themes, high contrast variants, monochrome and external themes. Support partial overrides, preview and reset, with global defaults and optional workspace overrides. Respect `NO_COLOR`.

Default to Unicode with ASCII fallback. Offer an Enhanced preset with optional Nerd Font icons and Powerline separators for context bars. Preserve source characters and terminal-controlled ligatures. Use supported terminal features with fallbacks and overrides, including true color, hyperlinks, focus reporting and synchronized output.

## Layout

Use Comfortable spacing throughout. Separate adjacent panes with shared rules. Keep workspace, change identity, important warnings and Ctrl+P in a compact header.

Selection changes only the background. Preserve the foreground, weight and dimming of every label, shortcut, marker and code token as the cursor moves. Use graphite (`#424242`) on dark backgrounds and pale gray (`#E2E6EB`) in the light theme. Extend row highlights to the pane edge. Highlight only the active label in a tab strip. Use reverse video in monochrome. Keep bulk marks and range markers distinct. Hotkeys, the pointer and the multi-line range marker share `appearance.accent`. The light theme defaults to `#991C58`. Other color themes default to `#FF91C8`.

Pin up to three clickable shortcut hints to the bottom of the focused pane. Leave a blank row above them and stop dividers before that row. Moving the selection within a pane keeps the footer in place. When a dialog or editor takes focus, show its controls there instead. Use bracketed accent keys and neutral labels. Leave a gap around titles and shortcuts embedded in editor borders. Draw only the exposed border segments.

Show the footer by default. Offer **Hide footer** in the command palette while visible and **Show footer** while hidden. Give all freed rows to the active view immediately, preserving focus, selection and scroll position. Remember the preference across launches and allow file configuration. Keep the palette, help, active prompts and important warnings accessible in either state.

- **Inbox:** One row per change. Preview the selected change alongside the table or below it on narrow screens. Include the description, relevant status and a code excerpt. Allow hiding the preview. Moving between rows leaves the review unopened.
- **Review:** Put the changed-file tree beside the diff. Open item details inline by default. Allow right docking. Keep the tree full height where space permits.
- **Files:** Compact single-child directories. Show progress, filename and outstanding activity. Offer grouping by progress, change type, discussions, findings or revision updates. Remember selection, expansion and scroll separately for Changes and Repository.
- **Panes:** Support keyboard and mouse resizing, collapse, zoom and exact restoration. Collapse secondary panes temporarily when space runs short. Restore preferred dimensions when space returns. Offer Standard, Focused, Assisted, Discussion, Exploration and custom layouts with reset.
- **Tabs:** Show when useful. Support switching, reordering, search, activity and unpublished work indicators, independent navigation and optional startup restoration. Closing a tab preserves the session.

Keep ordinary saves quiet. Announce completed background work briefly without stealing focus or covering active edits. Keep revision changes, access failures and publication problems visible until addressed. Make desktop notifications optional. Respect hidden agent conclusions on every surface.

## Reading and annotating code

Use syntax highlighting with muted `+` and `-` gutter markers. Reserve the continuous row highlight for the cursor. Emphasize meaningful intra-line differences. Fall back to plain text when parsing is unavailable or too costly. Render untrusted control sequences safely. Make suspicious characters and literal source sequences inspectable.

Default to one file, unified diff, both line numbers where space permits, soft wrapping with continuation markers and five context lines on either side where available. Offer horizontal scrolling when wrapping is off, continuous scrolling across files, aligned side-by-side comparisons with synchronized vertical scrolling and full-file views of either revision. Preserve the source location across changes of view.

Expand context by lines, enclosing function or full file. Merge overlapping context and show a compact sticky scope where reliable. Fold regions, hunks, structural blocks and reviewed sections on request. Indicate hidden changes and unresolved activity. Show whitespace changes by default. Indicate active filters persistently and retain original anchors.

Use conspicuous, clickable horizontal fold dividers with the hidden range and line count. Keep wrapped continuations, folds and inline details aligned across both revisions. When space runs short, move Files to a separate picker first, then temporarily use unified view. Restore the preferred layout when space returns.

At 96–119 columns Files uses a compact tree. Below 96, press `e` to open Files and Enter to return to code. Below 80 the diff temporarily uses unified view. Resizing leaves the saved split preference and pane widths intact. With wrapping off, click **Wrap** in the code header or choose **Toggle wrap** in Commands. In compact findings and wording dialogs, `m` shows more actions.

Show compact summaries beneath the last line of each anchor. Group by location and type. Indicate the full range on focus. Collapse resolved threads and keep outdated discussions accessible at their original revision. Reading mode temporarily hides annotations and secondary controls without losing work.

Support line, range, hunk and recognized function selection, plus independent investigation references. Keep selected code visible during inline composition. Allow expanding the editor below or to full screen. Start replacements from selected source, preview a miniature diff and require separate inclusion. Offer **Mark reviewed** and **Mark reviewed and advance**. Keep reviewed sections visible by default.

Keep unusual changes discoverable. Collapse generated files and lockfiles with explanations. Warn on minified files, load large files incrementally and show binary metadata, renames, submodule revisions and symlink targets. Evaluate optional terminal image previews separately.

## Keyboard and editing

V1 uses Standard by default. Offer extended Vim navigation, motions, counts, visual selection, window commands and modal editing. Customize either preset in files. Support contextual overrides, multiple bindings, sequences, explicit unbinding and restoring defaults by removing overrides. Diagnose conflicts and indistinguishable keys. Validate before reloading and preserve the last working bindings on failure. In Commands, F2 assigns a single shortcut for the focused pane. Backspace resets the assignment and Esc cancels.

Show effective bindings in the footer, contextual help and [command palette](experience.md#searchable-command-palette). Search help by action or key. Search commands by fuzzy match and synonyms. Prioritize relevant and recent actions without moving results under the cursor. Use **Go to** for files, symbols, lines, feedback and open reviews.

### Manual review baseline

The [keyboard walkthrough](https://github.com/jschraub/rednib/issues/12) and [assisted walkthrough](https://github.com/jschraub/rednib/issues/13) established these defaults. Center the Ctrl+P palette over the current view. Prioritize opening attached items, commenting and asking questions in the diff footer. Expose search, theme (Ctrl+T), layout (Ctrl+L) and context controls through the palette. Show changed preferences briefly, then restore review progress.

| Context | Behavior |
| --- | --- |
| Files | `e` or Tab from code jumps to Files. Up/Down browses. Enter opens the highlighted file. Right returns to the adjacent code pane without opening the highlighted file. |
| Diff | `D` switches unified and split views. Left/Right moves one pane at a time: Files ↔ unified, or Files ↔ Before ↔ After. Stop at the outer edges. Use `x` for nearby context and Ctrl+X to expand or collapse all context in this file. Keep selected lines visible. |
| Selection | Use whole source lines. Shift+Up/Down extends or shrinks a range. Releasing Shift retains it. Plain vertical movement or Escape clears it. Vim also supports `v`. |
| Annotation | `c` Comment, `a` Ask AI and `n` Private note open the same inline editor directly below the final selected line. Tab switches destination without losing text. Escape preserves unfinished text by destination and anchor. Saving ends selection and retains the draft's range. |
| Review | `d` Discussion, `e` Files, `Esc` Back, `r` Mark reviewed, `s` Submission preview, `?` Help. |

Skip empty alignment rows for keyboard, mouse and range selection. A blank source line with a line number remains selectable. On a horizontal move into a gap, land on the nearest visible source line. Returning immediately restores the original selection. After vertical movement, use the new location. If a pane has no source lines, skip it. Support [all annotation destinations on either revision](sessions.md#inspect-code-and-annotate).

In comments, notes, questions, proposed wording, summaries and skill edits, Enter inserts a newline. Use arrows, Home and End on logical lines. Hold Shift to extend a selection, `Ctrl+A` to select everything, `Ctrl+Z` to undo and `Ctrl+Y` to redo. A multiline paste is one edit. `Ctrl+P` opens editing commands. Esc closes Commands without touching the selection.

`Ctrl+S` saves annotations locally. In wording and summary editors, `Ctrl+S` or Esc returns the edited text to preview. **Add to review** or **Approve locally** is a separate decision. Preview edits live in memory until approved. In a skill edit, Esc cancels and `Ctrl+S` saves the recommendation. `Ctrl+K` keeps a separate revision after a conflict.

### Items on a line

Enter on any line in an anchor opens the attached item inline. Clicking a summary opens that exact item. Include unfinished text under its intended destination. With multiple types, show clickable tabs for the types present. Match tab, margin and summary colors. Bracket the active tab. Keep the box fixed at the original line, including when overlapping ranges end on different lines.

- Left/Right switches types. Rotate the summary list by whole groups. Show the expanded item first, the remaining items of its type below it, then other groups in tab order.
- Up/Down switches items within the current type on this line. Both axes wrap. Remember the current item per type until Escape returns to the original selection and restores pane navigation. PgUp/PgDn scroll long content.
- Keep author and reviewer responses together in their discussion thread. Navigate threads as items. Retain participant names, roles, publication and resolution status. Keep unpublished replies distinct.
- `e` resumes unfinished text or edits a saved draft, note or unsent question in place. Its saved destination stays fixed. Escape keeps unfinished edits. Ctrl+S saves locally.
- In a new annotation, press Tab or Shift+Tab or click Draft, Private note or Question. Brackets mark the current destination. **Save for later** keeps a question local. To change a saved item, choose **Convert annotation** or **Copy annotation** in Commands. When moving private text into a review draft, Ctrl+S opens a preview. Esc returns to editing. Press Ctrl+S in the preview to save locally. Publication still requires a separate submission.

### Assisted review alongside code

`R` previews [batch eligibility](inbox.md#start-agent-reviews-from-the-inbox) for selected inbox changes or opens inline setup for the current change. Show scope, agent, included questions, exclusions and reasons for skipped changes before starting. Keep manual review available as progress and findings arrive. Preserve the cursor, active item, scroll and editor contents. Retain received findings on interruption.

`Q` opens review-wide questions and `o` opens review-wide findings. Up/Down there crosses line boundaries. In the question editor Ctrl+G asks now and Ctrl+S saves for later. Enter on an individual saved question asks only that question. Label the separate batch action with its scope. `i` opens a follow-up on an answer or open finding. Preserve the exchange and return to the originating finding on Escape.

Inside a finding, `a` accepts and `d` dismisses. Acceptance requests wording and stays put unless automatic advancement is enabled. Show the proposed comment inline. `e` edits it. **Add to review** approves just that wording as a local draft. Keep [submission](submission.md) separate.

Ctrl+F searches the current file. Ctrl+Alt+F searches the complete contents of changed files. Ctrl+Shift+F searches the pinned repository, including unchanged files. Offer Shift+F from code when the terminal captures Ctrl+Shift+F, as Ghostty can. Keep lowercase `f` unbound. Tab or clicking the scope cycles through all three without losing the query. Search folded content too. Up/Down previews matches, Enter records the jump and Escape restores the original selection and folds. Respect [download safeguards](repositories.md) when expanding scope.

Record meaningful jumps per review. Restore revision, pane, selection, scroll, context and conversation on return. Escape backs out one level, leaving Vim insert mode first where applicable. Preserve unfinished text. Repeated Escape never quits. On deliberate quit, verify persistence and explain consequences for active work.

Disable ordinary single-key actions during text entry. Support multiline editing, word movement, selection, undo, redo, indentation and bracketed paste. Enter inserts a newline. Keep adding a local draft distinct from [publication](submission.md). Never bind irreversible operations to bare keys.

Offer external editing for substantial text, including criteria and writing guidance. Respect configured preferences, `$VISUAL` and `$EDITOR`. Restrict temporary file permissions, recover text on failure, clean up and restore focus.

## Mouse and clipboard

Enable mouse support where available with a quick capture toggle. Click to focus, drag to select whole lines in code and allow word selection in text editors. Scroll the hovered pane without stealing focus. Support context menus by right click and keyboard. Share selection across input methods. Offer keyboard equivalents for resizing and reordering tabs, questions, summary items and saved views.

Document terminal-native selection overrides. Copy original source without gutters, wrapping or annotations by default. Offer explicit copying of displayed diffs, paths, references, links, feedback and Markdown. Use system clipboard support where available and optional OSC 52 for explicit copy. Never read clipboard content automatically.

## Accessibility and prototype checks

V1 requires keyboard access, meaningful labels, predictable focus order, visible focus, non-color cues, reduced or disabled motion, adjustable notification timing and persistent access to important messages. Check narrow and short layouts, terminal zoom, monochrome and ASCII. Record gaps. Comprehensive assistive technology validation and a dedicated screen reader mode are outside V1 acceptance.

The [assisted prototype](https://github.com/jschraub/rednib/tree/998478079d8bcfab3f5ee0016d68f5197b9b8a57/prototype-assisted) uses synthetic changes, timed findings, canned answers and one fixed discussion. It only creates annotations on After. Pseudo-terminal checks covered pane navigation, grouped items, selection, editing, questions, wording and simulated submission. Validate Before annotations, multi-thread replies, persistence, live integrations and terminal behavior separately, including fonts, mouse capture, native copying and shortcuts in Ghostty, tmux and simpler terminals.
