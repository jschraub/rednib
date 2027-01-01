"""python3 checks/gitlab_positions.py BASE HEAD OUT"""
import os
import sys
import tempfile
from pathlib import Path

from screenshots import Screen, save, screenshots
from terminal import completed, gitlab_fixture, header, session, step


def capture(binary):
    with tempfile.TemporaryDirectory() as directory:
        home = Path(directory)
        gitlab_fixture(home)
        with session([binary.resolve()], home) as (fd, _, data):
            data = completed(fd, data, lambda d: "!42" in header(d, target=4))
            data += step(fd, b"\r")
            data = completed(fd, data, lambda d: b"jump(line)" in d)
            for key in b"cCheck empty files\x13\x10gitlab positions":
                data += step(fd, bytes([key]))
            screen = Screen()
            screen.update(data)
            if "Preview GitLab positions" in screen.text():
                data += step(fd, b"\r")
                data = completed(fd, data, lambda d: b"position_type" in d)
                screen = Screen()
                screen.update(data)
                assert "Check empty files" in screen.text()
            step(fd, b"\x1b")
            os.write(fd, b"q")
    return {"positions": screen.image()}


if __name__ == "__main__":
    for label, binary in zip(("before", "after"), sys.argv[1:3]):
        save(screenshots(Path(binary), True, capture), Path(sys.argv[3]) / label)
