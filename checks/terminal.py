"""Run from the workspace root with the path to the RedNib executable."""
import os
from pathlib import Path
import pty
import select
import struct
import subprocess
import sys
import tempfile
import termios
import time
import fcntl


def receive(fd, marker):
    data = bytearray()
    deadline = time.monotonic() + 5
    while marker not in data:
        if not select.select([fd], [], [], max(0, deadline - time.monotonic()))[0]:
            raise AssertionError((marker, data[-400:]))
        data.extend(os.read(fd, 65536))
    return bytes(data)


def check(binary, interrupt):
    master, slave = pty.openpty()
    before = termios.tcgetattr(slave)
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 36, 120, 0, 0))
    try:
        with tempfile.TemporaryDirectory() as home, subprocess.Popen(
            [binary], stdin=slave, stdout=slave, stderr=slave, cwd=home,
            env={"HOME": home, "TERM": "xterm-256color", "PATH": home}
        ) as process:
            try:
                data = receive(master, b"Preserve")
                assert b"\x1b[?1049h" in data
                if interrupt:
                    process.terminate()
                else:
                    os.write(master, b"q")
                assert process.wait(timeout=5) == 0
                data = receive(master, b"\x1b[?25h")
                assert b"\x1b[?1049l" in data
                assert termios.tcgetattr(slave) == before
            finally:
                if process.poll() is None:
                    process.kill()
    finally:
        os.close(master)
        os.close(slave)


if __name__ == "__main__":
    for interrupted in [False, True]:
        check(Path(sys.argv[1]).resolve(), interrupted)
    print("Terminal restored on quit and SIGTERM")
