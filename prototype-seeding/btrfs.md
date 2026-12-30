# Btrfs results for #17

**Status: measured on Linux.** APFS remains unmeasured. See the [repository access specification](https://github.com/jschraub/rednib/blob/main/docs/repositories.md) for the resulting design.

I ran three warm rounds per fixture on CachyOS, Linux 7.3.9-2-cachyos, Btrfs with `noatime`, SSD and `compress=zstd:1`, btrfs-progs 7.3, Git 2.98.0 and Python 3.14.10. I disabled compression in the disposable fixture directory and rejected encoded extents. On this volume a 1 MiB repeated-byte file and a 1 MiB random file both reported 1 MiB in `btrfs filesystem du` despite only the first having encoded extents. The figures below measure uncompressed file data allocation. See the [method](README.md) and [raw observations](btrfs.jsonl).

## Independent Git caches

Medians. Times are milliseconds. Seed and verification are separate. Space is additional exclusive KiB while the source still exists. Transfer is received Git pack KiB on local transport, verified in an untimed traced run.

| Fixture | Method | Seed | Verify | Pack KiB | Initial KiB | Full repack | Repacked KiB |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Text | Git transport | 65.98 | 72.09 | 3,448.75 | 3,528 | 75.19 | 3,536 |
| Text | Local clone without hardlinks | 5.30 | 74.24 | 0 | 3,528 | 75.12 | 3,536 |
| Text | Pack byte copy | 3.03 | 72.87 | 0 | 3,520 | 74.46 | 3,536 |
| Text | Pack reflink | 2.99 | 74.51 | 0 | 28 | 76.15 | 3,536 |
| Text | Blobless | 21.44 | 72.93 | 34.86 | 64 | 74.59 | 3,536 |
| Binary | Git transport | 172.01 | 144.66 | 45,076.92 | 45,116 | 379.71 | 45,116 |
| Binary | Local clone without hardlinks | 21.54 | 144.70 | 0 | 45,116 | 381.59 | 45,116 |
| Binary | Pack byte copy | 6.91 | 142.63 | 0 | 45,116 | 380.63 | 45,116 |
| Binary | Pack reflink | 3.94 | 146.30 | 0 | 28 | 378.40 | 45,116 |
| Binary | Blobless | 21.89 | 145.58 | 5.07 | 36 | 382.12 | 45,116 |

Blobless omitted 1,408 text blobs and 176 binary blobs. Fetching them all before verification added 3,413.92 KiB and 65.24 ms for text, 45,071.88 KiB and 170.63 ms for binary. Keep on-demand transfer separate from a complete offline seed.

For the binary fixture, the median of seed plus verification was 317.22 ms with Git transport, 150.11 ms with byte copying and 150.24 ms with reflinks. Verification dominated both copy paths. Reflinking saved storage until full repack. Each complete candidate survived removal of the source. Source file manifests matched, a missing pack failed verification, and an earlier verified cache remained usable. The server advertised filtering only when enabled. A cross-filesystem clone failed as required and unfiltered Git transfer succeeded.

**Decision:** retain Git transport with explicit ref selection for development clones. The test source was quiescent and contained only authorized objects. Real packs can mix review history with unrelated branches, stashes or unreachable objects. A reflink neither selects objects nor freezes Git writers. Reserve direct pack cloning for a future verified, consistent and scope-safe source. Keep blobless on-demand fetching when supported. Check size and obtain the required approval before widening a download.

## Three consumers at the same revision

Median wall times in milliseconds. The first checkout is native. The next two are provisioned sequentially. All three coexist. Unique MiB counts shared data once across the set. The enforced read-only case uses one checkout and three concurrent reader processes.

| Fixture | Method | First | Next two | Unique MiB |
| --- | --- | ---: | ---: | ---: |
| Text | Native detached | 30.82 | 62.30 | 36 |
| Text | Independent reflinks | 30.95 | 283.46 | 12 |
| Text | Shared read-only | 31.60 | — | 12 |
| Binary | Native detached | 13.68 | 26.44 | 96 |
| Binary | Independent reflinks | 14.11 | 167.46 | 32 |
| Binary | Shared read-only | 13.17 | — | 32 |

Three sandbox probes took 16.34 ms for text and 15.43 ms for binary. Each could read, and the mount refused edits and new files. Reflinking cut data allocation by two thirds. A four-byte edit added 4 KiB across the reflinked set. Flushing each template file first took 5,421.29 ms for text and 617.08 ms for binary, before the extra two checkouts took another 221.22 and 151.92 ms respectively.

Detached worktrees had separate metadata and indexes. Staging an edit changed neither sibling. Removing the edited tree and then the template preserved the survivor. Staging did add an object to the common repository that survived worktree removal. Never treat linked worktrees as access isolation.

**Decision:** keep object reads first. When read-only consumers need identical files and exclusions, prefer one clean checkout with enforced read-only access. Use separate native worktrees when independence is required. Consider reflinks when storage pressure warrants the extra provisioning time. The Python per-file clone and index refresh costs are part of these results. Larger repositories, a different implementation or compressed data could change the ranking.

## Large mixed repository

The [large fixture](README.md#large-mixed-repository) has 16,384 files across 32 revisions, a 1.00 GiB checkout and a 1.13 GiB packed object store. Three rounds covered 15 cache trials and nine worktree trials. All verification and recovery checks passed. See the [raw measurements](large.jsonl).

### First file versus complete history

Each column reports the median of three observations. **Seed + file** includes seeding and reading one changed source file from the pinned tip. **Complete** adds the remaining blob fetch when applicable and the full verification pass. Both columns sum the relevant timers within each round before taking the median. Neither includes the forced repack, space probes or time to create a worktree. Initial exclusive space was measured before the first file read.

| Method | Seed + file | Git pack through first file | Complete | Initial exclusive |
| --- | ---: | ---: | ---: | ---: |
| Git transport | 4,382 ms | 1.13 GiB | 8.67 s | 1.13 GiB |
| Local clone without hardlinks | 453 ms | 0 | 4.79 s | 1.13 GiB |
| Pack byte copy | 116 ms | 0 | 4.38 s | 1.13 GiB |
| Pack reflink | 18 ms | 0 | 4.34 s | 28 KiB |
| Blobless | 109 ms | 787 KiB | 8.95 s | 952 KiB |

Blobless transferred 803,650 bytes for commits and trees and 2,514 bytes for the changed file. That saved 99.93% of the initial Git payload compared with full transport. Fetching all 20,599 remaining blobs added 1,215,421,754 bytes. Full hydration erased the transfer advantage. Local copies use no Git transport but still require a complete, consistent and authorized source.

Reflinking saved about 99 ms over copying bytes through the first read. With verification included, the difference fell to about 40 ms. A forced single-thread full repack took 73–75 seconds across the trials and left every cache with 1,188,612 KiB of exclusive data. Keep that work outside interactive review and budget for loss of sharing. This measures a deliberate full rewrite, not routine incremental maintenance.

### Three consumers

| Provisioning | Median total | Unique checkout data |
| --- | ---: | ---: |
| One checkout, enforced read-only mounts | 0.69 s | 1,076 MiB |
| Three native detached worktrees | 2.13 s | 3,228 MiB |
| One native checkout and two independent reflinked worktrees | 8.44 s | 1,076 MiB |

Totals cover sequential checkout preparation. Three concurrent read-only probes took another 16 ms. Reflinking saved 2,152 MiB against native worktrees. A staged four-byte edit added 4 KiB of checkout data and left the siblings unchanged. The measured Python implementation clones files one by one and refreshes each independent index. These timings do not establish a lower bound for other implementations.

The large run supports the earlier proposal: retrieve only the needed objects for interactive browsing, use a shared clean checkout when all consumers have identical enforced read-only access, and prefer native detached worktrees for fast independent provisioning. Keep the scope and consistency gates for local pack reuse. The fixture has a high proportion of random binary data and short history. All transports were local and warm. Use separate measurements for actual host latency and UI budgets.

## Outstanding checks

Repeat on APFS with independent allocation measurements and platform-specific enforcement. Test long histories, cold reads and concurrent Git maintenance before extending these findings. No live host, agent, credential, developer clone or production cache was involved.
