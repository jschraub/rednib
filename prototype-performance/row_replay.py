"""Compare full and incremental output for the stationary cursor fixture only."""
from contextlib import redirect_stdout
import io
import json
import math
import re
import sys

from pty_baseline import measure


# The fixture emits positioned writes, each with its own style and reset.
WRITE = re.compile(rb"\x1b\[(\d+);(\d+)H\x1b\[([\d;]+)m([^\x1b]*)\x1b\[0m")


def rows(frame):
    prefix, clear, body = frame.partition(b"\x1b[2J")
    if not clear or not re.fullmatch(rb"(?:\x1b\[\?\d+[hl])*", prefix):
        raise ValueError("unexpected frame prefix")
    result = {}
    offset = 0
    for write in WRITE.finditer(body):
        if write.start() != offset:
            raise ValueError("unrecognized terminal sequence")
        result.setdefault(int(write[1]), []).append(write[0])
        offset = write.end()
    if offset != len(body):
        raise ValueError("incomplete frame")
    return {y: b"".join(parts) for y, parts in result.items()}


def replay(previous, current):
    # Clear stale suffixes and preserve overlapping writes in their original order.
    terminal = previous.copy()
    patch = bytearray()
    for y in sorted(previous.keys() | current.keys()):
        if previous.get(y) == current.get(y):
            continue
        patch.extend(f"\x1b[{y};1H\x1b[2K".encode())
        if y in current:
            patch.extend(current[y])
    erase = re.compile(rb"\x1b\[(\d+);1H\x1b\[2K")
    parts = erase.split(patch)
    for number, writes in zip(parts[1::2], parts[2::2]):
        y = int(number)
        terminal.pop(y, None)
        if writes:
            terminal[y] = bytes(writes)
    if terminal != current:
        raise ValueError("row replay diverged")
    return len(patch)


def benchmark(binary, width, height, split):
    previous = {}
    sizes = []

    def observe(action, output):
        nonlocal previous
        if action in ("open", "move"):
            current = rows(output)
            if action == "move":
                sizes.append((len(output), replay(previous, current)))
            previous = current

    with redirect_stdout(io.StringIO()):
        measure(binary, width, height, split, observe)
    print(json.dumps(dict(width=width, height=height, split=split, moves=len(sizes),
                          p95_bytes=[sorted(v)[math.ceil(.95*len(v))-1] for v in zip(*sizes)])))


if __name__ == "__main__":
    for dims in [(120, 36, False), (180, 54, True)]:
        benchmark(sys.argv[1], *dims)
