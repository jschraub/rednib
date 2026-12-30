"""Time the synthetic assisted-review binary at the local PTY boundary."""
from collections import defaultdict
import fcntl
import json
import math
import os
from pathlib import Path
import pty
import select
import struct
import subprocess
import sys
import termios
import time
import tty


def frame(master, start, end=b"[Ctrl+P] Commands"):
    output = bytearray()
    while not output.endswith(end + b"\x1b[0m"):
        if not select.select([master], [], [], 5)[0]:
            raise RuntimeError(f"missing frame terminator: {output[-100:]!r}")
        output.extend(os.read(master, 65536))
    return (time.perf_counter_ns() - start) / 1e6, output


def measure(binary, width, height, split, observe=None):
    samples = defaultdict(list)
    for trial in range(21):
        master, slave = pty.openpty()
        tty.setraw(slave)
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", height, width, 0, 0))
        cmd = [binary, "--enhanced"] + (["--split"] if split else [])
        start = time.perf_counter_ns()
        proc = subprocess.Popen(cmd, stdin=slave, stdout=slave, stderr=slave,
                                env={"PATH": os.environ["PATH"], "TERM": "xterm-256color"})
        try:
            elapsed, output = frame(master, start)
            if b"Review requests" not in output:
                raise RuntimeError("missing inbox")
            if trial:
                samples["startup"].append((elapsed, len(output)))

            def step(key, action, expected, end=b"[Ctrl+P] Commands"):
                start = time.perf_counter_ns()
                os.write(master, key)
                elapsed, output = frame(master, start, end)
                if expected not in output:
                    raise RuntimeError(f"{action}: missing {expected!r}")
                if observe and trial:
                    observe(action, bytes(output))
                if trial:
                    samples[action].append((elapsed, len(output)))

            step(b"\r", "open", b"src/recovery.rs:10")
            for i in range(10):
                step(b"\x1b[B", "move", b"src/recovery.rs:11")
                step(b"\x1b[A", "move", b"src/recovery.rs:10")
            step(b"e", "files", b"Open")
            step(b"\x1b[B", "browse", b"src/email.rs")
            step(b"\r", "switch", b"src/email.rs:10")
            step(b"F", "search_start", b"Find:", b"Esc Cancel")
            step(b"\x1b[200~disabled\x1b[201~", "search", b"src/account.rs:", b"Esc Cancel")
            if sys.platform.startswith("linux"):
                status = Path(f"/proc/{proc.pid}/status").read_text()
                if trial:
                    samples["peak_rss_kib"].append((int(status.split("VmHWM:")[1].split()[0]), 0))
        finally:
            proc.terminate()
            proc.wait(timeout=5)
            os.close(slave)
            os.close(master)
    for action, values in samples.items():
        times, sizes = map(sorted, zip(*values))
        n = len(values)
        print(json.dumps(dict(width=width, height=height, split=split, action=action,
                              n=n, p50=times[math.ceil(n*.50)-1], p95=times[math.ceil(n*.95)-1],
                              p95_bytes=sizes[math.ceil(n*.95)-1], max_bytes=max(sizes))))


if __name__ == "__main__":
    for dimensions in [(120, 36, False), (180, 54, True)]:
        measure(sys.argv[1], *dimensions)
