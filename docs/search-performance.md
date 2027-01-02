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
