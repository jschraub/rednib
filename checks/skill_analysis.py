"""python3 checks/skill_analysis.py BASE_TEST_BINARY HEAD_TEST_BINARY OUT"""
import os
import sys
import tempfile
from pathlib import Path

from installed import service
from publication import recording_host
from screenshots import Screen, save, screenshots
from terminal import completed, config, session, step


def capture(binary):
    with tempfile.TemporaryDirectory() as directory, recording_host("agent") as host:
        home = Path(directory)
        config(home, '[review]\nagent="opencode"\nmodel="openai/fixture"\n')
        args = [binary.resolve(), "--ignored", "--exact", "manual_review", "--nocapture"]
        with service(home, False), session(args, home, port=host.server_port, opencode="fake") as (fd, _, data):
            data = completed(fd, data, lambda d: b"TestReview" in d)
            data = data[data.index(b"\x1b[?1049h"):]
            data += step(fd, b"\r")
            data = completed(fd, data, lambda d: b"example.rs" in d)
            for key in b"ICheck bounds\x13\x10suggest a review skill":
                data += step(fd, bytes([key]))
            screen = Screen()
            screen.update(data)
            if "Suggest a review skill" in screen.text():
                for key in (b"\r", b" ", b"\r"):
                    data += step(fd, key)
                screen = Screen()
                screen.update(data)
                assert "Send to agent" in screen.text(), screen.text()
                step(fd, b"\x1b")
            step(fd, b"\x1b")
            os.write(fd, b"q")
        assert not host.writes and not (home / "requests").exists()
    return {"analysis": screen.image()}


if __name__ == "__main__":
    for label, binary in zip(("before", "after"), sys.argv[1:3]):
        save(screenshots(Path(binary), True, capture), Path(sys.argv[3]) / label)
