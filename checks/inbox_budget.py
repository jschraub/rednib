"""Linux PTY measurement. Use an optimized binary and a disposable Btrfs home."""
import argparse
from contextlib import contextmanager, nullcontext
import json
import math
import os
from pathlib import Path
import platform
import sqlite3
import statistics
import subprocess
import tempfile
import time

from terminal import DOWN, FRAME, header, receive, session, step


def elapsed(start):
    return (time.perf_counter_ns() - start) / 1e6


def stats(samples):
    ordered = sorted(samples)
    return dict(n=len(samples), median=statistics.median(samples),
                p95=ordered[math.ceil(len(samples)*.95)-1], maximum=ordered[-1])


@contextmanager
def reviews(binary, directory, observe=None):
    with tempfile.TemporaryDirectory(dir=directory) as root:
        with session([binary, "--demo"], Path(root), crash=True) as (fd, process, _):
            for key in (b" ", DOWN, b" ", DOWN, b" ", b"A"):
                step(fd, key)
            started = time.perf_counter_ns()
            frame = step(fd, b"\r")
            assert frame.count(b"Reviewing") == 3, frame[-300:]
            yield
            if observe:
                observe(process)
            # Each worker waits 650 ms before its first simulated result.
            assert elapsed(started) < 650 and process.poll() is None
            process.kill()
            assert process.wait() == -9


def sample(binary, directory, width, height, loaded, count):
    timings = {key: [] for key in ("startup", "move", "sync", "typing")}
    with tempfile.TemporaryDirectory(dir=directory) as root:
        home = Path(root)
        args = [binary, "--github", "sam", "org/ui"]
        with session(args, home) as (fd, _, _):
            os.write(fd, b"q")
        rows = [dict(id=i, number=i, repo=f"org/repo{(i-1)//10}", repo_id=(i-1)//10+1,
                     title=f"Original{i}", author="ren", revision="a"*40, direct=True,
                     created="2026-01-01T00:00:00Z") for i in range(1, 1001)]
        payloads = [json.dumps(rows)]
        for row in rows[:100]:
            row["title"] = f"Updated{row['id']}"
        payloads.append(json.dumps(rows))
        db = sqlite3.connect(next(home.rglob("inbox.sqlite")), isolation_level=None)
        # Hold the refresh lease on behalf of a second RedNib process. A
        # network response cannot race or replace the staged cache contents.
        db.execute("INSERT OR REPLACE INTO accounts VALUES ('sam',7,'org/ui')")
        db.execute("INSERT OR REPLACE INTO snapshots VALUES ('sam','org/ui',123,?)", (payloads[0],))
        db.execute("INSERT OR REPLACE INTO sync VALUES ('sam','org/ui',1,?,0)", (int(time.time())+3600,))
        for i in range(count):
            before, after = ("Updated", "Original") if i%2 else ("Original", "Updated")
            with reviews(binary, directory) if loaded else nullcontext():
                started = time.perf_counter_ns()
                with session(args, home, width, height=height) as (fd, _, initial):
                    timings["startup"].append(elapsed(started))
                    assert (before+"1").encode() in initial and b"shared" in initial, initial[:450]
                    started = time.perf_counter_ns()
                    moved = step(fd, DOWN)
                    timings["move"].append(elapsed(started))
                    assert before+"2" in header(initial+moved,width,4).split("│")[-1]
                    step(fd,b"\x10")
                    sync_started = time.perf_counter_ns()
                    db.execute("UPDATE snapshots SET payload=?,updated=updated+1", (payloads[1-i%2],))
                    started = time.perf_counter_ns()
                    typed = step(fd,b"z")
                    timings["typing"].append(elapsed(started))
                    assert b"z" in typed
                    step(fd,b"\x1b")
                    change = receive(fd,(after+"2").encode())
                    if FRAME not in change.split((after+"2").encode(),1)[1]:
                        change += receive(fd,FRAME)
                    timings["sync"].append(elapsed(sync_started))
                    assert after+"2" in header(initial+moved+change,width,4).split("│")[-1]
                    os.write(fd,b"q")
        db.close()
    return {k:stats(v) for k,v in timings.items()}


if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("binary",type=Path)
    parser.add_argument("--samples",type=int,default=100)
    parser.add_argument("--directory",type=Path,default=Path.home())
    args=parser.parse_args()
    binary=args.binary.resolve()
    print(platform.platform(),subprocess.check_output(["stat","-f","-c","%T",args.directory],text=True).strip(),
          next(s for s in Path("/proc/cpuinfo").read_text().splitlines() if s.startswith("model name")),
          Path("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor").read_text().strip(),flush=True)
    misses=[]
    for width,height in [(120,36),(180,54)]:
        for loaded in [False,True]:
            result=sample(binary,args.directory,width,height,loaded,args.samples)
            print(width,height,"three reviews" if loaded else "idle",json.dumps(result),flush=True)
            for key,limit in dict(startup=250,move=16,typing=16,sync=500).items():
                if result[key]["p95"]>limit or (key!="sync" and result[key]["maximum"]>100):
                    misses.append((width,loaded,key))
    if misses:
        raise SystemExit(f"Outside budget: {misses}")
