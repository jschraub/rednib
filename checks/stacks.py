"""python3 checks/stacks.py BASE_TEST_BINARY HEAD_TEST_BINARY OUT [--fold|--pin|--overview|--continue|--combined]"""
import os
from pathlib import Path
import sys
import tempfile

from publication import recording_host, pull, base
from screenshots import Screen, screenshots, save
from terminal import FRAME, completed, session, step


def capture(binary):
    if "--submission" in sys.argv:
        return submission(binary, binary == Path(sys.argv[2]))
    if "--integration" in sys.argv:
        from installed import service, config
        args = [binary.resolve(), "--ignored", "--exact", "manual_review", "--nocapture"]
        with tempfile.TemporaryDirectory() as directory, recording_host("agent-stack") as host, service(Path(directory), False):
            home = Path(directory)
            config(home, '[review]\nagent="opencode"\nmodel="openai/fixture"\n')
            (home/"mode").write_text("valid")
            with session(args, home, port=host.server_port, opencode="fake") as (fd, _, data):
                data = data[data.index(b"\x1b[?1049h"):]
                def wait(marker):
                    nonlocal data
                    def visible(frame):
                        view = Screen()
                        view.update(frame + FRAME)
                        return marker in view.text()
                    data = completed(fd, data, visible)
                    view = Screen()
                    view.update(data)
                    return view.image()
                def action(name):
                    nonlocal data
                    for ch in b"\x10" + name + b"\r":
                        data += step(fd, bytes([ch]))
                wait("SecondReview")
                data += step(fd, b"\r")
                wait("example.rs")
                action(b"start local review")
                action(b"combined stack diff")
                images = {"entry": wait("Combined / Read-only")}
                if binary == Path(sys.argv[2]):
                    action(b"stack integration review")
                    images["approval"] = wait("Enter Start one combined")
                    assert not (home/"requests").exists()
                    data += step(fd, b"\r")
                    images["report"] = wait("Possible panic")
                    data += step(fd, b"n")
                    wait("Private stack note")
                    data += step(fd, b"\x13")
                    assert len((home/"requests").read_text().splitlines()) == 1
                else:
                    step(fd, b"\x1b")
                os.write(fd,b"q")
            assert not host.writes
            return images
    if "--agent" in sys.argv:
        from installed import batch
        view=Screen()
        view.update(batch(binary.resolve(),stack=binary==Path(sys.argv[2]),capture=True))
        return {"stack-agent":view.image()}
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
        if "--inferred" in sys.argv:
            for row in host.stack:
                del row["stack"]
        if "--pin" in sys.argv:
            host.stack.append(dict(pull, id=89, number=8, title="Update keyboard help"))
        args = [binary.resolve(), "--ignored", "--exact", "manual_review", "--nocapture"]
        with session(args, home, port=host.server_port) as (fd, _, data):
            data = completed(fd, data, lambda d: b"Stack #42" in d if "--pin" in sys.argv else b"Store recommendations" in d)
            data = data[data.index(b"\x1b[?1049h"):]
            def screen():
                view = Screen()
                view.update(data)
                return view
            inbox = screen()
            if "--picker" in sys.argv:
                for ch in b"\x10toggle stack navigator\r":
                    data += step(fd,bytes([ch]))
                folded=screen()
                for ch in b"\x10stack overview\r":
                    data += step(fd,bytes([ch]))
                picker=screen()
                if binary==Path(sys.argv[2]):
                    assert "Continue #9" in folded.text(),folded.text()
                    assert "3 of 3 visible" in picker.text() and "[Enter] Open" in picker.text()
                    data += step(fd,b"\x1b[B")
                    data += step(fd,b"\r")
                    data = completed(fd,data,lambda d:b"example.rs" in d)
                    assert "Stack 2/3" in screen().text(),screen().text()
                else:
                    step(fd,b"\x1b")
                os.write(fd,b"q")
                assert not host.writes
                return {"picker":picker.image(),"folded":folded.image()}
            if "--preview" in sys.argv:
                assert ("0/3 visible complete" in inbox.text()) == (binary == Path(sys.argv[2])), inbox.text()
                os.write(fd, b"q")
                assert not host.writes
                return {"stack-preview":inbox.image()}
            if "--inferred" in sys.argv:
                assert ("Inferred Stack #9" in inbox.text()) == (binary == Path(sys.argv[2])), inbox.text()
                os.write(fd, b"q")
                assert not host.writes
                return {"inferred": inbox.image()}
            if any(flag in sys.argv for flag in ("--combined", "--origin", "--note","--navigate")):
                data += step(fd, b"\r")
                data = completed(fd, data, lambda d: b"example.rs" in d)
                for ch in b"\x10combined stack diff":
                    data += step(fd, bytes([ch]))
                after = binary == Path(sys.argv[2])
                if after or "--origin" in sys.argv or "--note" in sys.argv or "--navigate" in sys.argv:
                    data += step(fd, b"\r")
                    def combined(d):
                        current = Screen()
                        current.update(d + FRAME)
                        return "Combined / Read-only" in current.text() and "dddddddd" in current.text()
                    data = completed(fd, data, combined)
                    assert host.compares[-1].endswith(base + "..." + "d"*40)
                if "--note" in sys.argv:
                    if after:
                        for ch in b"\x10save private stack note\r":
                            data += step(fd, bytes([ch]))
                        data += step(fd, b"\x1b[200~Check fallback after the final change.\x1b[201~")
                        assert "Private stack note" in screen().text(), screen().text()
                        view = screen()
                        data += step(fd, b"\x13")
                        assert "Stack 1/3" in screen().text()
                    else:
                        view = screen()
                        step(fd, b"\x1b")
                    os.write(fd, b"q")
                    assert not host.writes
                    return {"note": view.image()}
                if "--navigate" in sys.argv or ("--origin" in sys.argv and after):
                    host.single_origin = True
                    for ch in b"\x10identify stack origin\r":
                        data += step(fd, bytes([ch]))
                    def identified(d):
                        current = Screen()
                        current.update(d + FRAME)
                        return "Changed lines from #9" in current.text()
                    data = completed(fd, data, identified)
                    assert len(host.compares) >= 5
                view = screen()
                if "--navigate" in sys.argv and after:
                    assert "Return to #9" in view.text()
                    for ch in b"\x10stack overview\r":
                        data+=step(fd,bytes([ch]))
                    assert "From #9" in screen().text(),screen().text()
                    data+=step(fd,b"\r")
                    data=completed(fd,data,lambda d:b"Verified member line" in d)
                    assert "Stack 1/3" in screen().text()
                    os.write(fd,b"q")
                    assert not host.writes
                    return {"combined":view.image()}
                data += step(fd, b"\x1b")
                assert "Stack 1/3" in screen().text(), screen().text()
                os.write(fd, b"q")
                assert not host.writes
                return {"combined": view.image()}
            if "--continue" in sys.argv:
                for ch in b"\x10toggle stack navigator\r":
                    data += step(fd, bytes([ch]))
                folded = screen()
                assert ("Continue stack" in folded.text()) == (binary == Path(sys.argv[2])), folded.text()
                data += step(fd, b"\r")
                data = completed(fd, data, lambda d: b"example.rs" in d)
                assert "Stack 1/3" in screen().text()
                os.write(fd, b"q")
                assert not host.writes
                return {"continue": folded.image()}
            if "--overview" in sys.argv:
                after = binary == Path(sys.argv[2])
                for ch in b"\x10stack overview":
                    data += step(fd, bytes([ch]))
                if after:
                    data += step(fd, b"\r")
                view = screen()
                if after:
                    assert "3 of 3 visible" in view.text() and view.text().count("Not started") == 3, view.text()
                step(fd, b"\x1b")
                os.write(fd, b"q")
                assert not host.writes
                return {"overview": view.image()}
            if "--pin" in sys.argv:
                data += step(fd, b"\x1b[B")
                after = binary == Path(sys.argv[2])
                if after:
                    for ch in b"\x10pin or unpin stack\r":
                        data += step(fd, bytes([ch]))
                pinned = screen()
                assert ("Pinned stack #42" in pinned.text()) == after, pinned.text()
                order = [line[2:6].strip() for line in pinned.text().splitlines()[3:7]]
                expected = ["#9", "#10", "#11", "#8"] if after else ["#8", "#9", "#10", "#11"]
                assert order == expected, order
                os.write(fd, b"q")
                assert not host.writes
                return {"pin": pinned.image()}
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


def submission(binary, consolidated):
    import json
    import sqlite3
    from terminal import DOWN, command, header, headers, palette_action, receive
    args = [binary.resolve(), "--ignored", "--exact", "manual_review", "--nocapture"]
    width = 72 if "--narrow" in sys.argv else 120
    with tempfile.TemporaryDirectory() as home, recording_host("agent-stack") as host:
        with session(args,home,width,port=host.server_port) as (fd,proc,data):
            headers[fd] = bytearray(data[data.index(b"\x1b[?1049h"):])
            def wait(marker):
                def visible(d):
                    view = Screen()
                    view.update(d + FRAME)
                    return marker in view.text()
                completed(fd, headers[fd], visible)
                view = Screen()
                view.update(headers[fd])
                return view
            wait("SecondReview")
            step(fd,b"\r")
            wait("example.rs")
            palette_action(fd, b"stack submission preview" if consolidated else b"submit review")
            wait("Submission preview")
            command(fd,b"summary Check the first member")
            command(fd,b"comment-only")
            view = wait("Check the first member")
            assert ("F8 only confirms #9" in view.text()) == consolidated, view.text()
            assert not host.writes
            os.write(fd,b"\x1b[19~")
            receive(fd,b"Reviewed")
            assert len(host.writes)==1 and "Check the first member" in str(host.writes[0])
            del headers[fd]
            proc.terminate()
        if consolidated:
            # The loopback GraphQL response still identifies #9. A request
            # for #10 must reject that identity, even with #9 already sent.
            with session(args,home,port=host.server_port) as (fd,proc,data):
                headers[fd] = bytearray(data[data.index(b"\x1b[?1049h"):])
                wait("SecondReview")
                if "#10" not in header(headers[fd], target=2):
                    step(fd,DOWN)
                step(fd,b"\r")
                wait("Stack 2/2")
                palette_action(fd,b"stack submission preview")
                wait("1 published")
                wait("Refresh failed")
                command(fd,b"summary Second member only")
                command(fd,b"comment-only")
                step(fd,b"\x1b[19~")
                assert len(host.writes)==1
                del headers[fd]
                proc.terminate()
            with sqlite3.connect(next(Path(home).rglob("reviews.sqlite"))) as db:
                rows = db.execute("SELECT state, work FROM reviews ORDER BY id").fetchall()
                assert len(rows)==2 and rows[0][0]=="completed" and rows[1][0]=="open"
                assert "Published" in json.loads(rows[0][1])["records"][0]["outcome"]
                assert not json.loads(rows[1][1])["records"]
        image = view.image()
        return {"submission": image.crop((0,0,image.width*width//120,image.height))}


if __name__ == "__main__":
    for label, binary in zip(("before", "after"), sys.argv[1:3]):
        save(screenshots(Path(binary), True, capture), Path(sys.argv[3]) / label)
