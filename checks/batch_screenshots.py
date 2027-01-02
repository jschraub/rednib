"""python3 checks/batch_screenshots.py BASE_TEST_BINARY OUT"""
import os
import sys
import tempfile
from pathlib import Path

from installed import binary, service
from publication import recording_host
from screenshots import Screen, save, screenshots
from terminal import DOWN, completed, config, header, headers, session, step


def capture(test):
    args = [test, "--ignored", "--exact", "manual_review", "--nocapture"]
    with tempfile.TemporaryDirectory() as directory, recording_host("agent-batch") as host, service(Path(directory), False):
        home = Path(directory)
        config(home, '[review]\nagent="opencode"\nmodel="openai/fixture"\n')
        with session(args, home, port=host.server_port, opencode="fake") as (fd, _, data):
            headers[fd] = bytearray(data)
            def render():
                screen = Screen()
                screen.update(bytes(headers[fd]).split(b"\x1b[?1049h", 1)[1])
                return screen
            headers[fd] = bytearray(completed(fd, data, lambda frame: any("SecondReview" in header(frame,target=y) for y in range(3,7))))
            for key in (b" ", DOWN, b" ", b"A"):
                step(fd, key)
            if "Checking 2 GitHub" in render().text():
                headers[fd] = bytearray(completed(fd, bytes(headers[fd]), lambda frame: any("2 eligible" in header(frame,target=y) for y in range(8,15))))
            screen = render()
            if "2 eligible" in screen.text():
                step(fd, b"\x1b")
            del headers[fd]
            os.write(fd,b"q")
        assert not host.writes and not (home/"requests").exists()
        return {"batch":screen.image()}


if __name__ == "__main__":
    for label, test in [("before", sys.argv[1]), ("after", binary())]:
        save(screenshots(test, True, capture), Path(sys.argv[2]) / label)
