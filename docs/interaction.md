# Visual design and terminal interaction

[Decision history](https://github.com/jschraub/rednib/issues/19) · [Everyday workflows](experience.md) · [Review sessions](sessions.md)

## The two pens

Center a red fountain pen nib between curly braces. The nib represents the reviewer at the center of the code. Keep the wordmark red. Use original artwork independent of installed fonts.

| Ink | Meaning |
| --- | --- |
| Red | Reviewer drafts and questions, including questions directed to an agent |
| Blue | Agent findings, answers and suggested wording. Blue is also the primary interface accent. |
| Amber | Private notes |
| Neutral | Other participants, identified by name and role |

Use ink on labels, icons and margins. Keep body text neutral by default. Show destination and publication status in words. Accepting a finding leaves proposed wording blue. **Add to review** turns that wording into a red reviewer-owned draft. Keep brand, authorship, diff, focus, error and blocking colors independently configurable.

Inherit the terminal palette and background by default. Offer RedNib light and dark themes, high contrast variants, monochrome and external themes. Support partial overrides, preview and reset, with global defaults and optional workspace overrides. Respect `NO_COLOR`.

Default to Unicode with ASCII fallback. Offer an Enhanced preset with optional Nerd Font icons and Powerline separators for context bars. Preserve source characters and terminal-controlled ligatures. Use supported terminal features with fallbacks and overrides, including true color, hyperlinks, focus reporting and synchronized output.

## Layout

Use Comfortable spacing throughout. Separate adjacent panes with shared rules. Reserve rounded borders for floating controls, with square and ASCII alternatives. Keep workspace, change identity and important warnings in a compact header. Show relevant, clickable bindings in a configurable, hideable footer. Keep focus, current item and bulk selection visually distinct.

Show the footer by default. Offer **Hide footer** in the command palette while visible and **Show footer** while hidden. Give all freed rows to the active view immediately, preserving focus, selection and scroll position. Remember the preference across launches and allow file configuration. Keep the palette, help, active prompts and important warnings accessible in either state.

- **Inbox:** One row per change. Preview the selected change alongside the table or below it on narrow screens. Include the description, relevant status and a code excerpt. Allow hiding the preview. Moving between rows leaves the review unopened.
- **Review:** Put the changed-file tree beside the diff. Open shared details below the diff on demand. Keep the tree full height. Allow right docking. Switch details between findings, comments, questions, notes and conversations.
- **Files:** Compact single-child directories. Show progress, filename and outstanding activity. Offer grouping by progress, change type, discussions, findings or revision updates. Remember selection, expansion and scroll separately for Changes and Repository.
- **Panes:** Support keyboard and mouse resizing, collapse, zoom and exact restoration. Collapse secondary panes temporarily when space runs short. Restore preferred dimensions when space returns. Offer Standard, Focused, Assisted, Discussion, Exploration and custom layouts with reset.
- **Tabs:** Show when useful. Support switching, reordering, search, activity and unpublished work indicators, independent navigation and optional startup restoration. Closing a tab preserves the session.

Keep ordinary saves quiet. Announce completed background work briefly without stealing focus or covering active edits. Keep revision changes, access failures and publication problems visible until addressed. Make desktop notifications optional. Respect hidden agent conclusions on every surface.

## Reading and annotating code

Use syntax highlighting on muted addition and deletion backgrounds with explicit `+` and `-` markers. Emphasize meaningful intra-line differences. Fall back to plain text when parsing is unavailable or too costly. Render untrusted control sequences safely. Make suspicious characters and literal source sequences inspectable.

Default to one file, unified diff, both line numbers where space permits, horizontal scrolling and five context lines on either side where available. Offer continuous scrolling across files, soft wrapping with continuation markers, aligned side-by-side comparisons with synchronized vertical scrolling and full-file views of either revision. Preserve the source location across changes of view.

Expand context by lines, enclosing function or full file. Merge overlapping context and show a compact sticky scope where reliable. Fold regions, hunks, structural blocks and reviewed sections on request. Indicate hidden changes and unresolved activity. Show whitespace changes by default. Indicate active filters persistently and retain original anchors.

Show compact summaries for visible annotations beneath the last selected line. Group by location and kind. Highlight the full range on focus. Open details on demand. Collapse resolved threads and keep outdated discussions accessible at their original revision. Preserve side-by-side alignment. Reading mode temporarily hides annotations and secondary controls without losing work.

Support line, range, hunk and recognized function selection, plus independent investigation references. Keep selected code visible during inline composition. Allow expanding the editor below or to full screen. Start replacements from selected source, preview a miniature diff and require separate inclusion. Offer **Mark reviewed** and **Mark reviewed and advance**. Keep reviewed sections visible by default.

Keep unusual changes discoverable. Collapse generated files and lockfiles with explanations. Warn on minified files, load large files incrementally and show binary metadata, renames, submodule revisions and symlink targets. Evaluate optional terminal image previews separately.

## Keyboard and editing

V1 uses Standard by default. Offer extended Vim navigation, motions, counts, visual selection, window commands and modal editing. Customize either preset in files. Support contextual overrides, multiple bindings, sequences, explicit unbinding and restoring defaults by removing overrides. Diagnose conflicts and indistinguishable keys. Validate before reloading and preserve the last working bindings on failure. Defer the in-app keybinding editor until after V1.

Show effective bindings in the footer, contextual help and [command palette](experience.md#searchable-command-palette). Search help by action or key. Search commands by fuzzy match and synonyms. Prioritize relevant and recent actions without moving results under the cursor. Use **Go to** for files, symbols, lines, feedback and open reviews.

### Manual review baseline

The [keyboard walkthrough](https://github.com/jschraub/rednib/issues/12) established these defaults. Center the Ctrl+P palette over the current view. Keep common review actions and Ctrl+F in the footer. Expose theme (Ctrl+T), layout (Ctrl+L), broader searches and Ctrl+X through the palette. Show changed preferences briefly, then restore review progress.

| Context | Behavior |
| --- | --- |
| Files | Left from code focuses Files. Up/Down browses. Enter opens the highlighted file. Right returns to the previous code and selection. |
| Diff | Highlight the current line with a subtle background and gutter marker. Right does nothing. Use `x` for nearby context and Ctrl+X to expand or collapse all context in this file. Keep selected lines visible. |
| Selection | Use whole source lines. Shift+Up/Down extends or shrinks a range. Releasing Shift retains it. Plain vertical movement or Escape clears it. Vim also supports `v`. |
| Annotation | `c` Comment, `a` Ask AI and `n` Private note open the same inline editor directly below the final selected line. Tab switches destination without losing text. Escape preserves unfinished text by destination and anchor. Saving ends selection and retains the draft's range. |
| Review | `d` Discussion, `e` Files, `b` Back, `r` Mark reviewed, `s` Submission preview, `?` Help. |

Ctrl+F searches the current file. Ctrl+Alt+F searches the complete contents of changed files. Ctrl+Shift+F searches the pinned repository, including unchanged files. Offer Shift+F from code when the terminal captures Ctrl+Shift+F, as Ghostty can. Keep lowercase `f` unbound. Tab or clicking the scope cycles through all three without losing the query. Search folded content too. Up/Down previews matches, Enter records the jump and Escape restores the original selection and folds. Respect [download safeguards](repositories.md) when expanding scope.

Record meaningful jumps per review. Restore revision, pane, selection, scroll, context and conversation on return. Escape backs out one level, leaving Vim insert mode first where applicable. Preserve unfinished text. Repeated Escape never quits. On deliberate quit, verify persistence and explain consequences for active work.

Disable ordinary single-key actions during text entry. Support multiline editing, word movement, selection, undo, redo, indentation and bracketed paste. Enter inserts a newline. Keep adding a local draft distinct from [publication](submission.md). Never bind irreversible operations to bare keys.

Offer external editing for substantial text, including criteria and writing guidance. Respect configured preferences, `$VISUAL` and `$EDITOR`. Restrict temporary file permissions, recover text on failure, clean up and restore focus.

## Mouse and clipboard

Enable mouse support where available with a quick capture toggle. Click to focus, drag to select whole lines in code and allow word selection in text editors. Scroll the hovered pane without stealing focus. Support context menus by right click and keyboard. Share selection across input methods. Offer keyboard equivalents for resizing and reordering tabs, questions, summary items and saved views.

Document terminal-native selection overrides. Copy original source without gutters, wrapping or annotations by default. Offer explicit copying of displayed diffs, paths, references, links, feedback and Markdown. Use system clipboard support where available and optional OSC 52 for explicit copy. Never read clipboard content automatically.

## Accessibility and prototype checks

V1 requires keyboard access, meaningful labels, predictable focus order, visible focus, non-color cues, reduced or disabled motion, adjustable notification timing and persistent access to important messages. Check narrow and short layouts, terminal zoom, monochrome and ASCII. Record gaps. Comprehensive assistive technology validation and a dedicated screen reader mode are outside V1 acceptance.

The reviewer accepted the manual workflow using synthetic changes. Pseudo-terminal checks exercised narrow and wide layouts, selection, draft preservation, search and simulated submission. Production work still needs visual refinement, live host validation and checks of fonts, mouse capture, native copying and shortcuts in Ghostty, tmux and simpler terminals.
