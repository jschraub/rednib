# How much does an independent copy cost?

Disposable [#17](https://github.com/jschraub/rednib/issues/17) experiment. The two questions are separate: how to populate a managed Git cache, and how to give three consumers working directories at one pinned revision. Neither experiment needs real accounts, a development clone or network access.

## Run

Use Python 3.9 or newer and a recent Git with protocol v2, partial clone and linked worktree support. On CachyOS use a Btrfs scratch directory with at least 3 GiB free, `chattr`, `filefrag`, `btrfs`, `bwrap`, `/usr/bin/python3` and a separate tmpfs at `/tmp`. The read-only check assumes the CachyOS `/usr/lib` layout and unprivileged user namespaces. Run as an ordinary user.

```sh
python3 prototype-seeding/measure.py --scratch "$HOME" --rounds 3 > btrfs.jsonl
python3 prototype-seeding/summarize.py < btrfs.jsonl
```

Use `--shape text --rounds 1` for a smaller smoke test. `--scratch` selects the parent of a new temporary directory. The harness only deletes its own fixtures. It sets a disposable home, ignores system and global Git settings, restricts Git to file transport, and never accepts an existing source repository. No root privileges, filesystem snapshots, system cache drops or changes to the volume configuration. Only the temporary Btrfs directory gets the no-compression flag.

On macOS use an APFS scratch volume and change the output filename. The untested Darwin path requests file clones with `clonefile`. It skips the Linux mount and cross-device probes. `st_blocks` can count shared APFS data more than once. The summary deliberately leaves exclusive and unique space blank there. Before drawing conclusions, instrument allocation on a dedicated, quiet APFS test volume, measure a real unsupported clone boundary, and verify enforced read-only sharing on macOS. Never infer physical savings from a successful API call alone.

## Reading the output

The two default fixtures each have one branch and four revisions. Every revision after the first replaces every eighth file. Text uses 1,024 generated source files with 192 declarations each. Binary uses 128 files of 256 KiB each. Each source is repacked and quiescent. Method order varies deterministically per round. Times are wall-clock milliseconds with warm local data. They exclude space measurement, validation and cleanup unless listed separately. No cold-cache, network latency or production scale claim.

| Cache method | Operation |
| --- | --- |
| `transport` | Bare single-branch Git clone over local Git transport with `--no-local --no-tags`. |
| `no-hardlinks` | Bare local clone with `--no-hardlinks`. Check the actual allocation and inode links. |
| `bytes` | Fresh bare repository. Copy only pack/index pairs in userspace and set the pinned ref. |
| `cow` | Same pack selection, using strict Linux FICLONE or Darwin clonefile. No silent byte-copy fallback. |
| `filtered` | Git transport with `blob:none`. Enumerate missing blobs, fetch them together and verify completeness before removing the fixture's promisor markers. |

Pack KiB counts Git pack payload, excluding protocol framing. A separate untimed transfer checks the stored size against `GIT_TRACE_PACKFILE` for each fixture and transport. A zero indicates no Git pack transfer. A local byte copy still reads and writes files. Filtered initial numbers exclude hydration. Its verify and repack numbers require hydration first. Repack uses `git repack -adf` to exercise a full rewrite. An incremental fetch need not cause this rewrite.

Every complete candidate must have the exact ref and reachable object set, no alternate or promisor dependency and single-link object files. With the source path unavailable, run strict fsck, stream all objects and read the comparison and a pinned file. Recheck after repack and again after deleting the source. Compare file contents, modes, mtimes, inodes and link counts across the whole source after every trial. Reject a missing pack while retaining a verified cache. Check advertised filter support on and off, exercise a failed cross-filesystem clone on Linux and simulate approval of a full transfer. These are controlled failures, not crash recovery tests.

## Working directories

Create one native detached worktree. Time provisioning the other two sequentially and keep all three registered at the same commit. `native` uses ordinary checkout for each. `cow` registers each additional worktree with `--no-checkout`, clones only the clean fixture's tracked `data/` files and initializes a separate Git index with `read-tree` and `update-index --refresh`. `cow-synced` measures flushing the template files separately before cloning. No `.git` pointer or index is copied. These fixtures deliberately exclude symlinks, submodules, filters and sparse paths.

Verify clean status, detached HEAD, distinct Git directories, separate indexes and independent file inodes. Mutate four bytes and stage the edit in the second tree. Check sibling bytes and indexes, remove the modified fixture, then remove the template and check the survivor again. The common Git object store remains shared. Staging leaves an extra blob there after cleanup, so each working-directory trial starts with a separate disposable copy of the verified cache. Preparing that copy is outside the checkout timings.

`readonly` uses one checkout and three concurrent Bubblewrap processes. Each receives a read-only mount of `data/` without Git metadata. Check reads and require `EROFS` on both modification and creation. Probe time includes starting three Python interpreters. This is a mount test, not a validation of a complete agent sandbox.

On Btrfs, flush measured files and reject encoded or delayed extents. Use `btrfs filesystem du --raw -s`. Cache **exclusive** space excludes extents still shared with the source. For all worktrees together **unique** space adds exclusive data to the shared set counted once. The checkout measurement excludes the common Git directory and administrative indexes. These figures measure file data extents, not filesystem metadata, inline data, temporary peaks, device writes or replicated physical sectors.

## Large mixed repository

```sh
python3 prototype-seeding/measure.py --scratch "$HOME" --shape large --rounds 3 > large.jsonl
python3 prototype-seeding/summarize.py < large.jsonl
```

This opt-in run checks for 40 GiB of free space at three rounds. It retains the replicas until the source is removed. Expect sustained CPU and disk activity. For a shorter run use `--rounds 1` (24 GiB free).

The fixture has 128 modules, 15,360 generated source files and 1,024 random assets of 896 KiB each. Each of the 31 subsequent commits replaces 128 source files and eight assets. One source file lives at the root of `data/` for the common edit and read probes. The checkout is 1,076,548,910 bytes. This fixture stresses checkout file count and binary transfer together. It has short linear history. Git automatic GC is disabled inside the experiment and pack generation uses one thread. The forced repack is a stress case. For large checkout measurements, 16 workers flush files outside the timed sections. The separate serial `cow-synced` variant is omitted.

Immediately after measuring the initial cache, time `git show` on `data/module000/source031.rs` at the pinned revision. That file changed in the last commit. Check its contents against the source and account separately for its Git pack payload, then hydrate all remaining history. `Seed + file` is the median of the two timed operations summed per round. It excludes space accounting and full integrity verification. It is a Git retrieval measurement, not application startup, a real host round trip or time to open a verified offline review.
