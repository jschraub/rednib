# Cached repository search on Linux

Run `cargo build --locked --release -p rednib` and
`python3 checks/search_budget.py target/release/rednib` with at least 24 GiB
free under `$HOME`. The script creates a disposable local Git history, clones
it without hardlinks and deletes the source before searching. It never needs a
host login. The fixture uses the [#17 generation order](https://github.com/jschraub/rednib/blob/5b14387a8244f4f15f22aaa8284ffccb180e3741/prototype-seeding/measure.py)
for 15,360 source files, 1,024 binary assets and 32 revisions.

I ran the optimized `Store::search` from `4ea2e58` on CachyOS 7.3.9-2,
Ryzen 9 7950X, powersave, Btrfs. The separate demo process used the
`158b7db` release build. Each cell is median / nearest-rank p95 / maximum
in milliseconds for 100 warm searches after one warm-up per query.

| Cache workload | Unique hit | No hit | Many hits, capped |
| --- | --- | --- | --- |
| Search alone | 71.61 / 74.48 / 76.50 | 71.11 / 73.45 / 76.25 | 56.89 / 59.32 / 61.79 |
| Git fsck, forced repack and pending reviews | 72.14 / 75.22 / 76.61 | 71.31 / 74.64 / 75.91 | 56.90 / 59.22 / 61.40 |

The loaded run cycled through 38 batches of three pending simulated reviews.
The search worker returns one vector. First availability and worker completion
coincide for a single hit. A miss has no first hit. The broad query matches
15,360 files. First availability coincides with the 10,000-result cutoff,
so there is no exhaustive completion time for that query. The TUI labels
cached results partial. The fixture checks each returned line, the known
path and result counts. It measures the worker independently of PTY drawing,
layout and SSH latency.

An earlier run without agent activity had maximum worker times of 105.22 ms
for a unique hit and 107.11 ms for a miss. Both were under the 2 s search
budget. An asynchronous worker duration alone cannot establish input latency.

## Terminal delivery and cancellation

Add `--tui` to the Python command on Linux. The optimized test executable
uses a loopback GitHub fixture and a real cached Git repository. The load
process used the `03911fb` release build. The loaded phase ran 140 batches
alongside verification and repacking. Each cell reports 100 samples in ms,
median / nearest-rank p95 / maximum.

| Layout and load | One hit | Miss | 10,000 paths, partial |
| --- | --- | --- | --- |
| Unified 120×36 idle | 101.41 / 107.77 / 110.28 | 100.89 / 106.39 / 109.43 | 101.07 / 107.77 / 110.02 |
| Unified loaded | 101.42 / 107.34 / 109.64 | 100.91 / 107.04 / 110.24 | 101.08 / 107.12 / 109.05 |
| Split 180×54 idle | 101.63 / 109.66 / 111.24 | 101.18 / 107.50 / 117.06 | 101.41 / 108.74 / 109.89 |
| Split loaded | 101.63 / 107.66 / 108.93 | 101.16 / 107.40 / 109.55 | 101.40 / 106.70 / 109.24 |

Enter starts the clock. The first matching terminal frame contains the entire
returned count. No intermediate hits appear. The miss reports possible
incomplete coverage. All four conditions exceeded 100 ms for background
delivery. I tested input responsiveness separately by sending Esc while
`/proc` showed an active `git grep` on a miss.

| Layout and load | Esc to pinned view | Esc to observed child removal |
| --- | --- | --- |
| Unified idle | 0.274 / 0.372 / 0.833 | 73.34 / 77.71 / 79.70 |
| Unified loaded | 0.278 / 0.354 / 0.419 | 71.36 / 75.74 / 77.61 |
| Split idle | 0.417 / 0.539 / 0.650 | 73.34 / 76.57 / 83.62 |
| Split loaded | 0.425 / 0.575 / 1.319 | 72.43 / 76.72 / 83.33 |

The UI dropped the job immediately. A blocked read can still wait for Git
to finish scanning. Cleanup includes 1 ms polling after the acknowledgement.
The longest observed Esc response was 1.319 ms. The PTY excludes SSH and
client rendering. The fixture recorded zero host writes.
