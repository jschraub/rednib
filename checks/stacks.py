"""python3 checks/stacks.py BASE_TEST_BINARY HEAD_TEST_BINARY OUT [--fold]"""
import os
from pathlib import Path
import sys
import tempfile

from publication import recording_host, pull, base
from screenshots import Screen, screenshots, save
from terminal import FRAME, completed, session, step


def capture(binary):
    titles = ["Store recommendations", "Edit personal guidance", "Analyze selected feedback"]
    rows = []
    parent = pull["base"]
    for i, title in enumerate(titles, 1):
        head = dict(ref=f"feature-{i}", sha="bcd"[i-1] * 40)
        stack = dict(id=130, number=42, position=i, size=3, base=dict(ref="main", sha=base))
        rows.append(dict(pull, id=90+i, number=8+i, title=title, stack=stack, base=parent, head=head))
        parent = dict(head, repo=parent["repo"])
    with tempfile.TemporaryDirectory() as home, recording_host("stack") as host:
        host.stack = list(reversed(rows))
        args = [binary.resolve(), "--ignored", "--exact", "manual_review", "--nocapture"]
        with session(args, home, port=host.server_port) as (fd, _, data):
            data = completed(fd, data, lambda d: b"Store recommendations" in d)
            data = data[data.index(b"\x1b[?1049h"):]
            def screen():
                view = Screen()
                view.update(data)
                return view
            inbox = screen()
            folding = "--fold" in sys.argv
            enabled = folding or binary == Path(sys.argv[2])
            assert ("Stack #42" in inbox.text()) == enabled, inbox.text()
            if folding:
                after = binary == Path(sys.argv[2])
                if after:
                    for ch in b"\x10toggle stack navigator\r":
                        data += step(fd, bytes([ch]))
                folded = screen()
                assert ("+ Stack #42" in folded.text()) == after, folded.text()
                assert ("#10" in folded.text()) != after, folded.text()
                os.write(fd, b"q")
                assert not host.writes
                return {"expanded": inbox.image(), "collapsed": folded.image()}
            data += step(fd, b"\x1b[B")
            data += step(fd, b"\r")
            data = completed(fd, data, lambda d: b"example.rs" in d)
            if enabled:
                for ch in b"\x10toggle stack navigator\r":
                    data += step(fd, bytes([ch]))
            review = screen()
            if enabled:
                assert "Stack 2/3" in review.text() and "} #11" in review.text(), review.text()
                data += step(fd, b"}")
                def opened(d):
                    view = Screen()
                    view.update(d + FRAME)
                    return "Stack 3/3" in view.text() and "example.rs" in view.text()
                data = completed(fd, data, opened)
                assert "Stack 3/3" in screen().text(), screen().text()
            os.write(fd, b"q")
        assert not host.writes
        return {"inbox": inbox.image(), "review": review.image()}


if __name__ == "__main__":
    for label, binary in zip(("before", "after"), sys.argv[1:3]):
        save(screenshots(Path(binary), True, capture), Path(sys.argv[3]) / label)
