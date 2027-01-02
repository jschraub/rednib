"""Warm SQLite resume, file switching and current-file search on Linux."""
import argparse
from contextlib import nullcontext
import json
import os
from pathlib import Path
import tempfile
import time

from diff_budget import seed
from inbox_budget import elapsed, reviews, stats
from terminal import DOWN, UP, completed, header, session, step


def measure(binary, width, height, loaded, count):
    samples = {k: [] for k in ("resume", "switch", "unique", "absent", "many")}
    with tempfile.TemporaryDirectory(dir=Path.home()) as tmp:
        home = Path(tmp)
        split = width == 180
        seed(binary, home, split)
        args = [binary, "resume", "1"]
        with session(args, home, width, height=height) as (fd, _, frame):
            if split and b"Before" not in frame:
                step(fd, b"D")
            os.write(fd, b"q")
        for i in range(count):
            with reviews(binary, Path.home()) if loaded else nullcontext():
                start = time.perf_counter_ns()
                with session(args, home, width, height=height) as (fd, _, initial):
                    samples["resume"].append(elapsed(start))
                    assert (b"Before" in initial) == split and b"value_000" in initial
                    screen = initial + step(fd, b"e")
                    screen += step(fd, DOWN if i % 2 == 0 else UP)
                    expected = f"module{1-i%2:03}.rs".encode()
                    start = time.perf_counter_ns()
                    frame = completed(fd, step(fd, b"\r"), lambda f: expected in f)
                    samples["switch"].append(elapsed(start))
                    screen += frame
                    assert expected.decode() in header(screen, width, 3), frame[:150]
                    for case, query, answer in [
                        ("unique", b"value_092", "1 / 1 for value_092"),
                        ("absent", b"notthere", "No matches in loaded lines"),
                        ("many", b"value_", "1 / 100 for value_"),
                    ]:
                        screen += step(fd, b"\x06")
                        screen += step(fd, b"\x1b[200~" + query + b"\x1b[201~")
                        start = time.perf_counter_ns()
                        result = completed(fd, step(fd, b"\r"), lambda f: b"\x1b[2;" in f)
                        samples[case].append(elapsed(start))
                        screen += result
                        assert answer in header(screen, width, 2), header(screen, width, 2)
                        if case != "absent":
                            screen += step(fd, b"\x1b")
                    os.write(fd, b"q")
    return {k: stats(v) for k, v in samples.items()}


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("--samples", type=int, default=100)
    args = parser.parse_args()
    misses = []
    for width, height in [(120, 36), (180, 54)]:
        for loaded in [False, True]:
            results = measure(args.binary.resolve(), width, height, loaded, args.samples)
            print(width, height, loaded, json.dumps(results), flush=True)
            for metric, result in results.items():
                budget = 100 if metric in ("resume", "switch") else 50
                if result["p95"] > budget or result["maximum"] > 100:
                    misses.append((width, loaded, metric))
    if misses:
        raise SystemExit(f"Outside budget: {misses}")
