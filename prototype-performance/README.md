# Performance baseline and cursor output investigation (#20)

## Local terminal baseline

Build `prototype-assisted/main.rs` from [9984780](https://github.com/jschraub/rednib/tree/998478079d8bcfab3f5ee0016d68f5197b9b8a57/prototype-assisted) with `rustc --edition=2021 -O -Dwarnings main.rs -o /path/to/bench-bin`. Run `python3 prototype-performance/pty_baseline.py /path/to/bench-bin` from the performance branch. The harness supplies a raw local pseudo-terminal. The launcher and compiler are outside the timing window.

[Linux measurements](linux.jsonl): CachyOS, rustc 1.101.0. Discard one warm-up per layout. Use 20 fresh processes per layout and 20 alternating adjacent moves per process. Times in milliseconds run from spawn or input write to receipt of the frame's final terminal sequence. `max_bytes` counts uncompressed PTY output. `peak_rss_kib` samples Linux process high-water RSS after the search. Percentiles use nearest rank.

| Layout | Startup p95 | Move p95 | Switch p95 | Search p95 | Largest move |
| --- | ---: | ---: | ---: | ---: | ---: |
| Unified 120×36 | 0.99 ms | 0.18 ms | 0.15 ms | 0.32 ms | 5,205 B |
| Split 180×54 | 0.99 ms | 0.23 ms | 0.20 ms | 0.28 ms | 9,685 B |

Five synthetic inbox entries and four in-memory files exercise rendering and input dispatch. The prototype clears and redraws the screen on each move. It has no persistent cache, real synchronization, actual repository search or live agents. PTY receipt excludes SSH, terminal rendering and display refresh. These numbers cannot establish production readiness.

## Investigating the 1 KiB cursor budget

Run `python3 -B prototype-performance/row_replay.py /path/to/bench-bin`. The probe repeats the same 400 adjacent moves per layout. The first p95 value counts the original bytes. The second counts a candidate output stream that clears and replaces only rows whose positioned writes changed. The replay checks every row's original text, styling and write order, including overlapping writes. It rejects unrecognized frame sequences.

| Layout | Full frame p95 | Changed rows p95 |
| --- | ---: | ---: |
| Unified 120×36 | 5,205 B | 673 B |
| Split 180×54 | 9,685 B | 891 B |

The full redraw exceeds the target in both layouts. Changed rows fit on this fixture. The assisted prototype is unchanged. This replay does not measure rendering latency, SSH throughput, actual terminal pixels or recovery after display invalidation. Verify those separately in production.

## Acceptance workload

Use optimized builds on Linux/Btrfs and macOS/APFS. Record hardware, filesystem, versions and power mode. Report each platform and layout separately. Run the baseline above, then test 1,000 cached changes across 100 repositories, a 200-file diff with 20,000 changed lines and 500 annotations, and a fully cached [16,384-file mixed repository](https://github.com/jschraub/rednib/blob/5b14387a8244f4f15f22aaa8284ffccb180e3741/prototype-seeding/README.md#large-mixed-repository). Repeat with 3 active simulated reviews and a 100-change sync burst. Test uninitialized storage and missing network separately from warm local reads. Record cold starts separately without flushing the user's system caches.

For each workload use at least 100 timed actions per metric, report p50, p95 and worst case. Measure through the first frame showing the requested result. For search use a known hit, no match and many matches. Record completion separately from first result. Run an additional SSH and tmux check with measured round-trip time and link rate. Report client-visible delay separately.

| V1 check | Target |
| --- | --- |
| Warm launch to usable cached inbox | p95 ≤250 ms, no network prerequisite |
| Cursor or typing response during sync and review | p95 ≤16 ms, no stall over 100 ms |
| Adjacent cursor move within a stationary viewport | p95 ≤1 KiB of output, excluding resize and scrolling |
| Open cached diff or switch cached file | p95 ≤100 ms |
| Current-file search / complete cached repository search | p95 ≤50 ms / ≤2 s, cancel acknowledged within 100 ms |
| Peak TUI RSS on large workload | ≤256 MiB. Record Git and agent process peaks separately |
| Sync burst from receipt to visible inbox update | p95 ≤500 ms. No lost input, cursor jumps or overwritten drafts |

Measure hosted responses, missing-object downloads, verification and repacks separately. Interactive targets still apply while those operations run. Show pending work within 100 ms. Never label a partial search complete. Investigate every miss and repeat the same test after a change. See the [performance specification](https://github.com/jschraub/rednib/blob/main/docs/performance.md) for acceptance criteria.
