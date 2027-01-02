"""Measure the production cache reader against the large #17 fixture."""
import argparse
import json
import math
import os
from pathlib import Path
import random
import shutil
import statistics
import subprocess
import tempfile
import threading
import time
from concurrent.futures import ThreadPoolExecutor

from terminal import DOWN, completed, header, paste, session, step


def fixture(home, env):
    # Same RNG and generation order as prototype-seeding/measure.py at 5b14387.
    src = home / "source"
    src.mkdir()

    def git(*args):
        return subprocess.check_output(["git", *args], cwd=src, env=env, text=True).strip()

    git("init", "-q", "-b", "main", "--template=")
    git("config", "gc.auto", "0")
    git("config", "pack.threads", "1")
    rng = random.Random(17)
    for revision in range(32):
        for module in range(128):
            folder = src / "data" / f"module{module:03}"
            folder.mkdir(exist_ok=True, parents=True)
            for n in (range(120) if not revision else [revision]):
                path = folder / f"source{n:03}.rs"
                if module == n == 0:
                    path = folder.parent / "file0000"
                path.write_text("".join(
                    f"pub const VALUE_{j}: u64 = {rng.getrandbits(60)};\n" for j in range(192)
                ))
            if not revision or module % 16 == revision % 16:
                for n in (range(8) if not revision else [revision % 8]):
                    (folder / f"asset{n}.bin").write_bytes(rng.randbytes(896 * 1024))
        git("add", "data")
        git("commit", "-qm", f"revision {revision}")
    git("repack", "-ad")
    git("prune-packed")
    assert len(git("ls-files").splitlines()) == 16384
    cache = home / "work/git/sam/org/ui"
    generation = cache / "generation-test"
    git("clone", "-q", "--bare", "--no-hardlinks", str(src), str(generation))
    (cache / "current").write_text(generation.name)
    env["REDNIB_BENCH_NEEDLE"] = (src / "data/module000/source031.rs").read_text().splitlines()[0]
    env["REDNIB_BENCH_HEAD"] = git("rev-parse", "HEAD")
    shutil.rmtree(src)
    return generation


def measure(test, env, repo, tui):
    if tui:
        return terminal_search(test, env, repo)
    raw = subprocess.check_output([test, "--ignored", "--nocapture"], env=env, text=True)
    results = {}
    for case in ("unique", "absent", "many"):
        values = sorted(float(s.split()[2]) for s in raw.splitlines() if s.startswith(f"sample {case} "))
        n = len(values)
        assert n == int(env["REDNIB_BENCH_COUNT"])
        results[case] = dict(n=n, median=statistics.median(values),
                             p95=values[math.ceil(.95*n)-1], maximum=values[-1])
    return results


def grep_child(process):
    for children in Path(f"/proc/{process.pid}/task").glob("*/children"):
        try:
            for pid in children.read_text().split():
                child = Path("/proc") / pid
                if b"\0grep\0" in (child / "cmdline").read_bytes():
                    return child
        except FileNotFoundError:
            continue
    return None


def terminal_search(test, env, repo):
    import publication
    from unittest.mock import patch
    count = int(env["REDNIB_BENCH_COUNT"])
    results = {}
    for width, height in ((120, 36), (180, 54)):
        samples = {k: [] for k in ("unique", "absent", "many", "cancel", "cleanup")}
        with tempfile.TemporaryDirectory(dir=env["REDNIB_BENCH_ROOT"]) as tmp:
            home = Path(tmp)
            (home / "git").symlink_to(shutil.which("git"))
            cache = home / ".local/state/rednib/default/git/sam/org/ui"
            cache.parent.mkdir(parents=True)
            cache.symlink_to(repo.parent, target_is_directory=True)
            sha = env["REDNIB_BENCH_HEAD"]
            args = [Path(test).resolve(), "--ignored", "--exact", "manual_review", "--nocapture"]
            with patch.object(publication, "head", sha), patch.dict(publication.pull["head"], sha=sha), \
                    publication.recording_host("success") as host, \
                    session(args, home, width, port=host.server_port, height=height) as (fd, proc, data):
                completed(fd, data, lambda f: b"TestReview" in f)
                prior = completed(fd, step(fd, b"\r"), lambda f: b"example.rs" in f)
                if width == 180:
                    assert b"Before" in step(fd, b"D")
                for _ in range(count):
                    for case, query, answer in [
                        ("unique", env["REDNIB_BENCH_NEEDLE"], "1 paths /"),
                        ("absent", "NO_SUCH_CONSTANT", "No cached results"),
                        ("many", "pub const VALUE_0:", "10000 paths /"),
                        ("cancel", "NO_SUCH_CONSTANT", "Returned to pinned view"),
                    ]:
                        step(fd, b"F")
                        paste(fd, query.encode())
                        start = time.perf_counter_ns()
                        pending = step(fd, b"\r")
                        if case == "cancel":
                            deadline = time.monotonic() + 2
                            while not (child := grep_child(proc)):
                                assert time.monotonic() < deadline, "grep never observed"
                                time.sleep(.001)
                            start = time.perf_counter_ns()
                            pending += step(fd, b"\x1b")
                        end = completed(fd, pending, lambda f: header(prior + f, width, 2).startswith(answer))
                        samples[case].append((time.perf_counter_ns()-start)/1e6)
                        if case == "cancel":
                            while child.exists():
                                assert time.monotonic() < deadline, "grep still running"
                                time.sleep(.001)
                            samples["cleanup"].append((time.perf_counter_ns()-start)/1e6)
                        prior = end
                        if case in ("unique", "many"):
                            assert "partial" in header(end, width, 2)
                            prior = step(fd, b"\x1b")
                os.write(fd, b"q")
                assert not host.writes
        for case, values in samples.items():
            values.sort()
            results[f"{width}-{case}"] = dict(n=count, median=statistics.median(values),
                p95=values[math.ceil(.95*count)-1], maximum=values[-1])
    return results


def simulate(binary, home, stop, ready):
    # The demo emits its first response after 650 ms. Keep cycling batches
    # while Git verifies and repacks the disposable cache.
    batches = 0
    while not stop.is_set():
        with tempfile.TemporaryDirectory(dir=home) as tmp:
            with session([binary, "--demo"], Path(tmp), crash=True) as (fd, process, _):
                for key in (b" ", DOWN, b" ", DOWN, b" ", b"A"):
                    step(fd, key)
                assert step(fd, b"\r").count(b"Reviewing") == 3
                batches += 1
                ready.set()
                stop.wait(.5)
                process.kill()
    return batches


def run(test, binary, home, count, tui):
    env = dict(PATH=os.environ["PATH"], HOME=str(home), LC_ALL="C",
               GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull, GIT_ALLOW_PROTOCOL="file",
               GIT_AUTHOR_NAME="Reviewer", GIT_COMMITTER_NAME="Reviewer",
               GIT_AUTHOR_EMAIL="test@example.invalid", GIT_COMMITTER_EMAIL="test@example.invalid",
               REDNIB_BENCH_ROOT=str(home), REDNIB_BENCH_COUNT=str(count))
    repo = fixture(home, env)
    idle = measure(test, env, repo, tui)
    print("idle", json.dumps(idle), flush=True)
    stop = threading.Event()
    workers = []

    def stress(args, runs):
        while not stop.is_set():
            status = subprocess.run(["git", "-c", "pack.threads=1", *args], cwd=repo,
                                    env=env, stdout=subprocess.DEVNULL).returncode
            runs.append(status)
            if status:
                break

    for args in (["fsck", "--full"], ["repack", "-adf"]):
        runs = []
        thread = threading.Thread(target=stress, args=(args, runs))
        workers.append((thread, runs))
        thread.start()
    with ThreadPoolExecutor(max_workers=1) as pool:
        ready = threading.Event()
        batches = pool.submit(simulate, binary, home, stop, ready)
        try:
            assert ready.wait(10)
            loaded = measure(test, env, repo, tui)
            print("loaded", json.dumps(loaded), flush=True)
        finally:
            stop.set()
            for thread, _ in workers:
                thread.join()
            print("simulated batches", batches.result())
    for _, runs in workers:
        assert runs and not any(runs), runs
    for result in (idle, loaded):
        for key, case in result.items():
            assert case["p95"] <= 2000
            if key.endswith("cancel"):
                assert case["maximum"] <= 100


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--samples", type=int, default=100)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--tui", action="store_true")
    args = parser.parse_args()
    assert args.samples > 0 and shutil.disk_usage(Path.home()).free > 24 * 1024**3
    artifacts = subprocess.check_output([
        "cargo", "test", "--release", "--locked",
        *(["--bin", "rednib"] if args.tui else ["-p", "rednib-infra", "--test", "search_budget"]),
        "--no-run", "--message-format=json"
    ])
    binary, = [a["executable"] for a in map(json.loads, artifacts.splitlines()) if a.get("executable")]
    with tempfile.TemporaryDirectory(dir=Path.home()) as tmp:
        run(binary, args.binary.resolve(), Path(tmp), args.samples, args.tui)
