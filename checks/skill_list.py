"""python3 checks/skill_list.py BASE HEAD OUT"""
import json
import os
import sqlite3
import sys
import tempfile
from pathlib import Path

from screenshots import Screen, save, screenshots
from terminal import session, step


def capture(binary):
    with tempfile.TemporaryDirectory() as directory:
        home = Path(directory)
        with session([binary.resolve(), "--demo"], home) as (fd, _, data):
            for key in b"\x10review skill recommendations":
                data += step(fd, bytes([key]))
            screen = Screen()
            screen.update(data)
            if "Review skill recommendations" in screen.text():
                data += step(fd, b"\r")
                items = [
                    dict(original=text, wording=text, reason=reason, repository="studio/parser",
                         reviews=[4, 9], decision=decision)
                    for text, reason, decision in [
                        ("Check parser fixes for malformed input tests.",
                         "Two reviews asked for regression tests covering truncated records.", "Pending"),
                        ("Keep file reads outside the parser.", "Separate parsing from I/O.", "Approved"),
                        ("Require a snapshot for every error.", "Repeated question.", "Disapproved"),
                    ]
                ]
                with sqlite3.connect(next(home.rglob("reviews.sqlite"))) as db:
                    db.execute("INSERT INTO skill_recommendations VALUES('demo',1,?)", (json.dumps(items),))
                data += step(fd, b"r")
                screen = Screen()
                screen.update(data)
                assert "truncated records" in screen.text(), screen.text()
            step(fd, b"\x1b")
            os.write(fd, b"q")
    return {"skills": screen.image()}


if __name__ == "__main__":
    for label, binary in zip(("before", "after"), sys.argv[1:3]):
        save(screenshots(Path(binary), True, capture), Path(sys.argv[3]) / label)
