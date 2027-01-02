# Performance budgets and investigation

[Decision history](https://github.com/jschraub/rednib/issues/20) · [Interaction](interaction.md) · [Repository access](repositories.md)

## V1 budgets

Apply these targets separately on Linux and macOS, both at rest and during background work. A missed target requires investigation. Keep the target in force while the cause is unresolved.

| Operation | Measurement | Target |
| --- | --- | ---: |
| Warm startup | Launch to a usable cached inbox without waiting for the network | p95 ≤250 ms |
| Cursor movement and typing | Input to visible response, measured separately | p95 ≤16 ms |
| Adjacent cursor movement | Uncompressed terminal output per move within a stationary viewport, excluding resize and scroll | p95 ≤1,024 bytes |
| Open cached diff or switch cached file | Input to first usable viewport, measured separately | p95 ≤100 ms |
| Current-file search | Query to complete matches | p95 ≤50 ms |
| Repository search | Query to complete results across the cached fixture | p95 ≤2 s |
| TUI memory | Peak resident memory during the large workload | ≤256 MiB |
| Background sync | Receipt of a change burst to visible inbox update | p95 ≤500 ms |
| Cancellation | Input to visible acknowledgement | p95 ≤100 ms |

No individual interactive stall may exceed 100 ms, including during synchronization, verification, repacks and agent reviews. A slow operation can remain pending while the interface responds. Show pending work within 100 ms. Preserve input, focus and drafts. Distinguish cancellation acknowledgement from completed cleanup and partial results from complete searches.

## Measurement conditions

Use optimized builds on Linux/Btrfs and macOS/APFS. Record build revision, hardware, OS, filesystem, terminal dimensions, power mode, cache state and load. Report each platform, layout and test condition independently. Record cold launches, uninitialized storage and missing network separately from warm reads. Never flush a user's system caches.

- Exercise unified 120×36 and split 180×54 layouts. Include stationary adjacent moves, typing, scrolling and file switches. Check that the visible content and selection are correct.
- Use 1,000 cached changes across 100 repositories, a 200-file diff with 20,000 changed lines and 500 annotations, and the fully cached [16,384-file mixed repository](https://github.com/jschraub/rednib/blob/5b14387a8244f4f15f22aaa8284ffccb180e3741/prototype-seeding/README.md#large-mixed-repository). Search for a known hit, no hits and many matches. Report first result and completion separately.
- Repeat with three simulated reviews in progress and a 100-change sync burst. Exercise maintenance separately. Record hosted responses, downloads, verification and repacks outside the local operation timings. Include any resulting input stalls. Report Git and agent memory peaks separately.
- Collect at least 100 observations per percentile metric per condition. Record sample count, median, nearest-rank p95 and maximum. Measure local input through receipt of the first frame showing the requested result at the pseudo-terminal. Check actual display over SSH and tmux separately, recording round-trip time, link rate and client-visible delay.

## Linux annotated review, 158b7db

Run `python3 checks/diff_budget.py target/release/rednib` after the release build. On CachyOS 7.3.9-2, Btrfs, Ryzen 9 7950X, powersave, I resumed a disposable SQLite review with 200 files, 20,000 additions and 500 notes. Each timing is median / nearest-rank p95 / maximum in ms over 100 actions. The loaded runs use three pending simulated reviews in another process.

| Layout and load | Adjacent move | Typing | Scroll | Resize | TUI peak KiB |
| --- | --- | --- | --- | --- | --- |
| Unified 120×36 idle | 0.85 / 0.92 / 1.47 | 0.73 / 0.78 / 1.13 | 0.85 / 1.06 / 1.40 | 0.90 / 1.11 / 1.47 | 24852 |
| Unified 120×36 loaded | 1.14 / 1.70 / 5.78 | 0.90 / 1.26 / 6.08 | 1.16 / 1.64 / 6.40 | 1.26 / 1.78 / 6.11 | 23920 |
| Split 180×54 idle | 1.30 / 1.42 / 1.77 | 1.18 / 1.30 / 1.40 | 1.31 / 1.49 / 2.23 | 1.39 / 1.52 / 1.86 | 25612 |
| Split 180×54 loaded | 1.57 / 2.15 / 6.70 | 1.27 / 1.71 / 8.48 | 1.34 / 1.76 / 7.71 | 1.51 / 2.02 / 6.19 | 25620 |

Adjacent output was constant at 434 bytes unified and 375 split. The simulation process peaked at 11,256 KiB in each loaded condition. No Git or external agent process ran. The fixture checks the selected and previous line styles, crosses a viewport boundary for every scroll, alternates width by two columns and verifies the complete saved note after exit. I discarded an earlier scroll series that accepted unrelated repaints (0.011 ms median under load). The replacement waits for the expected highlighted line.

## Linux cached file navigation, 158b7db

Run `python3 checks/file_budget.py target/release/rednib`. This uses the annotated review fixture and hardware above. Resume includes launching a fresh process and rendering the saved SQLite review. Switching starts at Enter on the highlighted file. Current-file search starts at Enter and returns the first hit and total count in the same frame. The fixture verifies one hit, no hits and 100 hits in loaded lines. Each cell is median / nearest-rank p95 / maximum in ms across 100 actions.

| Layout and simulated reviews | Resume | Switch | One hit | Miss | Many |
| --- | --- | --- | --- | --- | --- |
| Unified 120×36, zero | 26.24 / 30.46 / 34.73 | 0.91 / 1.19 / 2.31 | 0.48 / 0.53 / 0.87 | 0.86 / 1.04 / 1.39 | 0.87 / 1.02 / 1.29 |
| Unified 120×36, three | 25.18 / 30.47 / 67.55 | 0.92 / 1.20 / 1.38 | 0.48 / 0.55 / 1.93 | 0.87 / 1.03 / 1.29 | 0.87 / 1.08 / 1.48 |
| Split 180×54, zero | 29.08 / 32.14 / 37.60 | 1.36 / 1.53 / 1.91 | 1.28 / 1.46 / 1.80 | 1.26 / 1.55 / 1.70 | 1.26 / 1.40 / 1.70 |
| Split 180×54, three | 29.61 / 35.91 / 38.14 | 1.37 / 1.57 / 1.99 | 1.29 / 1.56 / 1.84 | 1.27 / 1.50 / 1.66 | 1.27 / 1.52 / 1.77 |

The mixed-repository benchmark ran separately on the same machine during this run. Its phase was uncontrolled. These results distinguish the number of pending simulated reviews only.

## When a target is missed

1. Record the target, observed value, workload, environment, revision and reproduction steps. Preserve the failing measurement. Flag the affected check as outside budget.
2. Reproduce under the same conditions. Isolate the dominant cost with a trace, profile or controlled comparison. If the measurement is faulty, document the error and rerun the corrected test.
3. Test a change against the same workload. Compare before and after, including correctness, memory and other affected budgets. Retain a regression check.
4. Report the result and any remaining gap. Keep unresolved misses visible in release readiness with an owner and next investigation. Changing a budget requires an explicit decision with evidence. Passing another platform or averaging conditions together cannot clear a miss.

## Linux cached inbox, 158b7db

Run `cargo build --release --locked -p rednib` and `python3 checks/inbox_budget.py target/release/rednib`. The test creates temporary homes under the user's home directory to use the same filesystem. `--directory PATH` selects another parent. No cache flush or live credentials are required.

I measured CachyOS 7.3.9-2, Btrfs, Ryzen 9 7950X, powersave governor. Each cell reports median / nearest-rank p95 / maximum in milliseconds for 100 warm observations. The local PTY starts a fresh process for every sample. The inbox has one layout at both sizes. Startup ends when the first usable frame shows the cached selection and pending shared refresh.

| PTY and load | Startup | Move | Palette typing | Sync |
| --- | --- | --- | --- | --- |
| 120×36 idle | 10.30 / 15.33 / 23.42 | 0.32 / 0.43 / 0.64 | 0.88 / 1.11 / 1.18 | 159.82 / 164.87 / 165.68 |
| 120×36 three reviews | 8.52 / 13.73 / 14.19 | 0.32 / 0.40 / 0.58 | 0.91 / 1.15 / 1.20 | 159.69 / 164.85 / 165.83 |
| 180×54 idle | 10.46 / 16.36 / 20.56 | 0.38 / 0.48 / 0.67 | 0.89 / 1.17 / 1.34 | 159.96 / 166.32 / 169.54 |
| 180×54 three reviews | 8.97 / 14.41 / 15.23 | 0.38 / 0.55 / 0.63 | 0.95 / 1.16 / 1.25 | 160.39 / 165.16 / 172.04 |

The fixture holds the refresh lease and writes a 1,000-change snapshot spanning 100 repositories. It changes 100 titles while the command palette is open, types a character and closes the palette. Sync includes the SQLite write through the first frame showing the updated selected item. The loaded condition runs three simulated reviews in a separate RedNib process during their first response delay. This measures concurrent pending work. It excludes hosted latency, result streaming and physical SSH display time.

The assisted prototype redrew the entire screen for adjacent moves. A Linux replay of 400 movements per layout reduced p95 output from 5,205 to 673 bytes unified and 9,685 to 891 bytes split by replacing only changed rows. This is evidence for incremental rendering. Production acceptance still requires the actual renderer and representative workloads.
