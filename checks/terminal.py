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
import json
import signal
import sqlite3
import re
import unicodedata
from contextlib import contextmanager


headers = {}


def header(data, width=120, target=1):
    """Replay the absolute cursor moves and styled runs in the first row."""
    row, column = 1, 1
    cells = [" "] * width
    for part in re.split(r"(\x1b\[[0-?]*[ -/]*[@-~])", data.decode(errors="replace")):
        if part.startswith("\x1b["):
            if part.endswith("H"):
                pos = part[2:-1].split(";")
                row, column = (int(n or 1) for n in (pos + ["1"])[:2])
            if part == "\x1b[2J":
                cells = [" "] * width
        elif row == target:
            for ch in part:
                if 1 <= column <= width:
                    cells[column - 1] = ch
                column += 2 if unicodedata.east_asian_width(ch) in "FW" else 1
    return "".join(cells)


def drain_until(fd, done, failure):
    # A full PTY can block the repaint preceding the simulated host write.
    deadline = time.monotonic() + 5
    while not done():
        remaining = deadline - time.monotonic()
        assert remaining > 0, failure
        if select.select([fd], [], [], min(remaining, 0.05))[0]:
            os.read(fd, 65536)


def receive(fd, marker):
    data = bytearray()
    deadline = time.monotonic() + 5
    while marker not in data:
        if not select.select([fd], [], [], max(0, deadline - time.monotonic()))[0]:
            raise AssertionError((marker, data[-400:]))
        chunk = os.read(fd, 65536)
        data.extend(chunk)
        if fd in headers:
            headers[fd].extend(chunk)
    return bytes(data)


FRAME = b"\x1b[?25l"
DOWN, UP = b"\x1b[B", b"\x1b[A"
CLICK = b"\x1b[<0;5;4M"


def step(master, keys):
    os.write(master, keys)
    return receive(master, FRAME)


def completed(fd, initial, ready):
    """Allow unrelated repaints, but only match through a complete frame."""
    data = bytearray(initial)
    deadline = time.monotonic() + 5
    while True:
        end = data.rfind(FRAME)
        if end >= 0 and ready(data[:end]):
            return bytes(data)
        left = deadline - time.monotonic()
        if left <= 0 or not select.select([fd], [], [], left)[0]:
            raise AssertionError(("expected terminal state", data[-400:]))
        chunk = os.read(fd, 65536)
        assert chunk, "terminal closed early"
        data.extend(chunk)
        if fd in headers:
            headers[fd].extend(chunk)


@contextmanager
def session(command, home, width=120, mono=False, failure=False, port=None, crash=False, exit_test=False, opencode=False, height=36):
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", height, width, 0, 0))
    before = termios.tcgetattr(slave)
    env = {"HOME": str(home), "TERM": "xterm-256color", "PATH": str(home)}
    if exit_test:
        env["REDNIB_EXIT_TEST"] = "welcome" if exit_test=="welcome" else "1"
        if "LLVM_PROFILE_FILE" in os.environ:
            env["LLVM_PROFILE_FILE"] = os.environ["LLVM_PROFILE_FILE"]
    if port:
        env["REDNIB_TEST_PORT"] = str(port)
    if opencode:
        assert port
        if opencode == "live":
            env["PATH"] = "/usr/bin"
    if mono:
        env["NO_COLOR"] = "1"
    try:
        with subprocess.Popen(
            command, stdin=slave, stdout=slave, stderr=slave, cwd=home, env=env,
            start_new_session=True
        ) as process:
            try:
                data = receive(master, b"\x1b[?1049l" if failure else FRAME)
                assert b"\x1b[?1049h" in data
                yield master, process, data
                if crash:
                    drain_until(master, lambda: process.poll() is not None,
                                "client did not reach the simulated crash")
                    assert process.returncode == -signal.SIGKILL
                    return
                if not failure:
                    data = receive(master, b"\x1b[?1049l\x1b[?25h")
                assert process.wait(timeout=5) == 0
                # Darwin sets PENDIN when ICANON is restored. Exercise a shell
                # line to let the kernel process pending input before comparing
                # every flag, including PENDIN, with the original settings.
                os.write(master, b"shell-ready\n")
                assert select.select([slave], [], [], 2)[0], "input not restored"
                assert os.read(slave, 128) == b"shell-ready\n"
                assert b"\x1b[?1006l" in data and b"\x1b[?25h" in data
                after = termios.tcgetattr(slave)
                assert after == before, [(i, a, b) for i, (a, b) in enumerate(zip(before, after)) if a != b]
            finally:
                if process.poll() is None:
                    process.kill()
    finally:
        os.close(master)
        os.close(slave)


def config(home, text):
    file = home / ".config/rednib/config.toml"
    file.parent.mkdir(parents=True, exist_ok=True)
    file.write_text(text)
    return file


def first_use(binary, home, harness=False):
    from publication import recording_host
    home=Path(home)
    args=[binary,"--exact","quit_with_active_review","--nocapture"] if harness else [binary]
    mode="welcome" if harness else False
    with session(args, home, 80, height=24,exit_test=mode) as (fd, _, start):
        assert all(label in header(start,80,y) for y,label in [(9,"Connect GitHub"),(11,"Connect GitLab"),(13,"Explore demo")])
        assert b"Preserve" not in start
        step(fd,b"\r")
        paste(fd,b"sam")
        completed(fd,step(fd,b"\r"),lambda d:b"credential" in d)
        step(fd,b"\x1b")
        os.write(fd,b"\x1b[<0;18;13M")
        receive(fd,b"Preserve")
        os.write(fd,b"q")
    gitlab_fixture(home)
    config(home,"")
    with session(args, home,exit_test=mode) as (fd, _, start):
        headers[fd]=bytearray(start)
        step(fd,DOWN)
        step(fd,b"\r")
        paste(fd,b"sam")
        step(fd,b"\r")
        paste(fd,b"studio/tools/editor")
        step(fd,b"\r")
        checked=completed(fd,headers[fd],lambda d: "Verified: GitLab @sam" in header(d,target=15))
        del headers[fd]
        assert b"!42" not in checked
        os.write(fd,b"\r")
        receive(fd,b"!42")
        os.write(fd,b"q")
    if harness:
        config(home,"mouse=false\n")
        with session(args,home,exit_test=mode) as (fd,p,_):
            assert not select.select([fd],[],[],0.15)[0], "idle chooser repainted"
            p.terminate()
        config(home,"")
        with session(args,home,exit_test=mode) as (fd,_,_):
            os.write(fd,b"\x1b")
        for response in ['{"errors":[{"message":"synthetic-private"}]}', 'invalid']:
            (home/"page.json").write_text(response)
            with session(args,home,exit_test=mode) as (fd,_,_):
                step(fd,DOWN)
                step(fd,b"\r")
                paste(fd,b"sam")
                step(fd,b"\r")
                paste(fd,b"studio/tools/editor")
                failed=completed(fd,step(fd,b"\r"),lambda d:b"Cannot" in d)
                assert b"synthetic-private" not in failed
                step(fd,b"\x1b")
                os.write(fd,b"q")
        with recording_host("success") as host, session(args,home,port=host.server_port,exit_test=mode) as (fd,_,start):
            headers[fd]=bytearray(start)
            step(fd,b"\r")
            for ch in b"sam":
                step(fd,bytes([ch]))
            step(fd,b"\r")
            checked=completed(fd,headers[fd],lambda d:"Verified: GitHub @sam" in header(d,target=15))
            del headers[fd]
            assert b"Repositories" not in checked and host.identities==1
            os.write(fd,b"\r")
            receive(fd,b"Repositories")
            os.write(fd,b"q")
            assert not host.writes


def round_trip(binary, home, vim):
    if vim:
        original = 'mouse=false\n[keyboard]\npreset="vim"\n[keyboard.inbox]\nOpen=["o"]\n"Toggle preview"=[]\n'
        file = config(home, original)
    with session([binary,"--demo"], home, 64 if vim else 120, vim) as (fd, process, start):
        assert b"Preserve" in start and b"RedNib" in start
        step(fd, b"\x1b[200~q\x1b[201~")
        if vim:
            assert b"?1006h" not in start and b"38;5;" not in start
            for key in [CLICK, b"\r", b"p"]:
                frame=step(fd,key)
                assert b"src/" not in frame
                start+=frame
            file.write_text(original + 'Quit=["o"]\n')
            assert "Conflicting" in header(start+step(fd,b"\x1b[15~"),64,2)
            file.write_text(original)
            step(fd, b"\x1b[15~")
        assert b"#407" in step(fd, b"j" if vim else DOWN)
        assert b"sync.rs" in step(fd, b"o" if vim else b"\r")
        step(fd, b"h" if vim else b"e")
        assert b"CHANGELOG" in step(fd, b"j" if vim else DOWN)
        assert b"CHANGELOG" in step(fd, b"\r")
        assert b"Commands" in step(fd, b"\x10")
        for key in b"quit":
            step(fd, bytes([key]))
        step(fd, b"\x1b")
        fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 18, 48, 0, 0))
        process.send_signal(signal.SIGWINCH)
        narrow = receive(fd, FRAME)
        assert b"CHANGELOG" in narrow
        assert "[Esc] Back" in header(narrow, width=48, target=18)
        if not vim:
            assert b"#407" not in step(fd, b"b")
        assert b"#407" in step(fd, b"b" if vim else b"\x1b")
        step(fd, b"\x1b")
        step(fd, b"\x1b")
        os.write(fd, b"q")
    if vim:
        assert file.read_text() == original


def mouse(binary, home):
    with session([binary,"--demo"], home) as (fd, _, start):
        assert b"?1006h" in start
        assert b"#407" in step(fd, CLICK)
        assert b"sync.rs" in step(fd, CLICK)
        step(fd, CLICK)
        assert b"CHANGELOG" in step(fd, CLICK)
        step(fd, b"\x1b")
        step(fd, b"\x1b[<0;67;8M")
        step(fd, b"\x1b[<32;61;8M")
        step(fd, b"\x1b[<0;61;8m")
        step(fd, b"\x14")
        step(fd, b"\x10")
        for key in b"hide footer":
            step(fd, bytes([key]))
        step(fd, b"\r")
        palette_action(fd, b"hide diff signs")
        os.write(fd, b"q")
    with session([binary,"--demo"], home) as (_, process, start):
        assert b"Quit" not in start and b"48;2;66;66;66" in start
        assert "│".encode() in start
        state = (home / ".local/state/rednib/interface.toml").read_text()
        assert "inbox = 50" in state
        assert "diff_signs = false" in state
        process.terminate()


def resize(binary, home):
    config(home, 'theme="ascii"\n')
    with session([binary,"--demo"], home) as (fd, process, start):
        assert start.isascii()
        assert b"editor.rs" in step(fd, b"\x1b[<0;4;36M")
        step(fd, b"\x1b")
        step(fd, b"\x10")
        for key in b"back":
            step(fd, bytes([key]))
        step(fd, b"\r")
        step(fd, b"\x1b")
        fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 16, 50, 0, 0))
        process.send_signal(signal.SIGWINCH)
        receive(fd, FRAME)
        assert b"editor.rs" not in step(fd, b"\x1b[<0;4;36M")
        assert b"editor.rs" in step(fd, b"\x1b[<0;4;16M")
        os.write(fd, b"q")


def cached_inbox(binary, home):
    helper = home / "gh"
    helper.write_text("#!/bin/sh\necho called >> calls\necho synthetic-private >&2\nexit 1\n")
    helper.chmod(0o700)
    args = [binary, "--github", "sam", "org/ui"]
    with session(args, home) as (fd, _, data):
        if b"credentials" not in data:
            data += receive(fd, b"credentials")
        assert b"synthetic-private" not in data
        assert "No proposed changes" not in header(data,target=3)
        assert "Sign-in required" in header(data,target=3),header(data,target=3)
        os.write(fd, b"q")
    db = home / ".local/state/rednib/default/inbox.sqlite"
    rows = [dict(id=i, number=i, repo="org/ui", repo_id=1, title=f"Fix{i}", author="ren",
                 revision="abcd", direct=True, created="2026-01-01T00:00:00Z") for i in range(1, 1001)]
    with sqlite3.connect(db) as conn:
        conn.execute("INSERT INTO accounts VALUES ('sam',7,'org/ui')")
        conn.execute("INSERT INTO snapshots VALUES ('sam','org/ui',123,?)", (json.dumps(rows),))
    conn.close()
    started = time.monotonic()
    with session(args, home) as (fd, _, data):
        print("Cached 1000-row startup ms:", round((time.monotonic()-started)*1000, 2))
        assert b"Fix1" in data and b"synthetic-private" not in data
        headings = header(data, target=3)
        first = header(data, target=4)
        assert "Title" in headings and "Author" in headings and "Age" in headings, headings
        assert first.index("Fix1") == headings.index("Title"), first
        assert first.index("@ren") == headings.index("Author"), first
        assert "org/ui" not in first[:60] and "Ready" not in first[:60], first
        assert b"Refreshing" in data and b"cached" in data
        if b"credentials" not in data:
            data += receive(fd, b"credentials")
        assert "Refreshing" not in header(data, target=2)
        with session(args, home) as (other, _, second):
            assert b"Fix1" in second
            assert (home / "calls").read_text().splitlines() == ["called", "called"]
            os.write(other, b"q")
        # Later launches can exit before the helper runs. Stop recording calls
        # so a late shell cannot recreate the file during home cleanup.
        helper.write_text("#!/bin/sh\nexit 1\n")
        step(fd, DOWN)
        details = completed(fd, step(fd, b"\r"), lambda frame: b"Diff" in frame)
        assert b"Diff" in details and "│".encode() not in details
        step(fd, b"\x1b")
        assert "📌".encode() in step(fd, b"P")
        assert b"Fix1" in step(fd, b"P")
        palette_action(fd, b"pin")
        headers[fd] = bytearray()
        palette_action(fd, b"filter inbox")
        field = "\n".join(header(headers[fd], target=i) for i in range(14, 23))
        assert "Filter inbox" in field and ":filter" not in field, field
        for ch in b"missing":
            step(fd, bytes([ch]))
        step(fd,b"\r")
        assert "No changes match" in header(headers[fd],target=3)
        step(fd, b"\x1b")
        step(fd, DOWN)
        step(fd, DOWN)
        for command in [b":history\r", b":mine\r", b":hidden\r", b":filter missing\r"]:
            for ch in command[:-1]:
                step(fd, bytes([ch]))
            step(fd,b"\r")
            expected = "No changes match" if command.startswith(b":filter") else "Sign-in required"
            assert expected in header(headers[fd],target=3),header(headers[fd],target=3)
            assert b"Fix2" in step(fd, b"\x1b")
            opened = completed(fd, step(fd, b"\r"), lambda frame: b"Fix3" in frame and b"Diff" in frame)
            assert b"Fix3" in opened and b"Diff" in opened, opened[:350]
            assert b"Fix2" in step(fd, b"\x1b")
        os.write(fd, b"q")
    with session(args, home) as (fd, _, data):
        assert data.index(b"Fix2") < data.index(b"Fix1")
        os.write(fd, b"q")
    with session(args[:3], home) as (fd, _, data):
        assert b"Repositories" in data and b"Fix2" not in data
        if b"Cannot list" not in data:
            data+=receive(fd,b"Cannot list")
        headers[fd]=bytearray(data)
        palette_action(fd,b"startup preferences")
        assert "Last repository" in header(headers[fd],target=17),header(headers[fd],target=17)
        del headers[fd]
        step(fd, DOWN)
        step(fd, b"\x1b")
        os.write(fd,b"q")
    with session(args[:3], home) as (fd, _, data):
        assert b"Repositories" in data and b"Fix2" not in data
        if b"Cannot list" not in data:
            receive(fd,b"Cannot list")
        palette_action(fd,b"startup preferences")
        step(fd, DOWN)
        step(fd,b"\r")
        os.write(fd,b"q")
    with session(args[:3], home) as (fd, _, data):
        assert b"Fix2" in data
        os.write(fd,b"q")
    with session([binary,"--github","sam","org/other"],home) as (fd,_,data):
        data = completed(fd, data, lambda frame: "No cache / org/other" in header(frame, target=2))
        assert b"Fix2" not in data
        os.write(fd,b"q")
    with session(args,home) as (fd,_,data):
        assert b"Fix2" in data
        os.write(fd,b"q")
    with session(args[:3], home) as (fd, _, data):
        assert b"Fix2" in data
        headers[fd] = bytearray(data)
        os.write(fd, b"\x1b")
        while "Repositories" not in header(headers[fd]):
            receive(fd, FRAME)
        os.write(fd, b"P")
        receive(fd, b"Pinned")
        os.write(fd, b"\r")
        receive(fd, b"Fix2")
        row = header(headers[fd], target=4)
        assert 0 < row.find("Fix2") < row.find("📌"), row
        os.write(fd, b"\x1b")
        while "Repositories" not in header(headers[fd]):
            receive(fd, FRAME)
        del headers[fd]
        os.write(fd, b"q")
    with session(args, home) as (fd, _, data):
        assert b"Fix2" in data
        headers[fd] = bytearray(data)
        os.write(fd, b"\x1b")
        receive(fd, b"Cannot list")
        assert "Search repositories" in header(headers[fd], target=3)
        assert not header(headers[fd], target=4).strip()
        assert "Pinned" in header(headers[fd], target=5)
        row = header(headers[fd], target=6)
        assert 0 < row.find("ui") < row.find("org") < row.find("1000"), row
        assert "📌" not in row
        palette_action(fd, b"unpin repository")
        assert "Recently opened" in header(headers[fd],target=5)
        palette_action(fd,b"remove from recently opened")
        assert "org  (1)" in header(headers[fd],target=5)
        assert "ui" in header(headers[fd],target=6)
        os.write(fd,b"\r")
        receive(fd,b"Fix2")
        os.write(fd,b"\x1b")
        receive(fd,b"Cannot list")
        assert "Recently opened" in header(headers[fd],target=5)
        step(fd,b"/")
        step(fd,b"z")
        assert "No matching" in header(headers[fd],target=4)
        step(fd,b"\x1b")
        step(fd,b"P")
        assert "Pinned" in header(headers[fd],target=5)
        palette_action(fd, b"hide icons")
        assert "Pinned" in header(headers[fd], target=5)
        step(fd, b" ")
        assert "+ Pinned (1)" in header(headers[fd], target=5)
        assert not header(headers[fd], target=6).strip()
        del headers[fd]
        os.write(fd, b"q")
    with session(args, home) as (fd, _, data):
        assert "📌".encode() not in data and "✒".encode() not in data
        assert "Pin" in header(data, target=4)
        assert "📌".encode() in palette_action(fd, b"show icons")
        headers[fd] = bytearray(data)
        os.write(fd, b"\x1b")
        receive(fd, b"Cannot list")
        assert "+ Pinned (1)" in header(headers[fd], target=5)
        step(fd,b" ")
        assert "ui" in header(headers[fd],target=6)
        del headers[fd]
        os.write(fd, b"q")
    with session(args, home) as (fd, _, data):
        headers[fd] = bytearray(data)
        os.write(fd, b"\x1b")
        receive(fd, b"Cannot list")
        assert "ui" in header(headers[fd],target=6)
        del headers[fd]
        os.write(fd, b"q")


def gitlab_fixture(home):
    config(home, "[workspace]\ngitlab='sam'\ngitlab_project='studio/tools/editor'\n")
    cli = home / "glab"
    cli.write_text("""#!/bin/sh
case "$*" in
"api --hostname gitlab.com --paginate projects/9/merge_requests/42/discussions?per_page=100") exec /bin/cat "$HOME/threads.json";;
"api --hostname gitlab.com --paginate projects/9/merge_requests/42/draft_notes?per_page=100") echo '[]'; exit 0;;
"api --hostname gitlab.com projects/9/merge_requests/42/approvals") echo '{"id":100,"iid":42,"project_id":9,"approved_by":[],"approvals_left":1}'; exit 0;;
esac
[ "$*" = "api --hostname gitlab.com graphql --input -" ] || exit 1
body=$(/bin/cat)
case "$body" in
*RedNibDiff*) /bin/cat "$HOME/diff.json";;
*'"iids":["42"]'*) /bin/cat "$HOME/current.json";;
*'"iids":["41"]'*)
    /bin/cat "$HOME/link.json"
    ;;
*)
    /bin/cat "$HOME/page.json"
    ;;
esac
""")
    cli.chmod(0o700)
    rows = []
    for i, title in enumerate(["Preserve the cursor when switching files", "Retry interrupted downloads",
                               "Handle an empty response body"]):
        rows.append(dict(id=f"gid://gitlab/MergeRequest/{100+i}", iid=str(42-i),
                         title=title, state="opened", draft=i == 1, sourceBranch="fix/cursor", targetBranch="main",
                         author={"username": ["lee", "pat", "alex"][i]}, approved=False,
                         createdAt="2026-05-12T00:00:00Z", updatedAt="2026-05-14T00:00:00Z",
                         description="Remember each file’s position when returning from another tab.",
                         reviewers={"nodes": []}, assignees={"nodes": []},
                         conflicts=False, userDiscussionsCount=2,
                         currentUserTodos={"nodes":[{"action":"mentioned"}]},
                         headPipeline={"status": "SUCCESS"}, userPermissions={"createNote": True,"canApprove":True}))
    refs = dict(baseSha="a"*40, startSha="b"*40, headSha="c"*40)
    rows[0].update(diffHeadSha=refs["headSha"], diffRefs=refs)
    data = dict(currentUser=dict(id="gid://gitlab/User/7", username="sam"),
                project=dict(id="gid://gitlab/Project/9", fullPath="studio/tools/editor",
                             mergeRequests=dict(pageInfo={"hasNextPage": False}, nodes=rows)))
    (home / "page.json").write_text(json.dumps({"data": data}))
    data["project"]["mergeRequests"]["nodes"] = [rows[0]]
    (home / "current.json").write_text(json.dumps({"data": data}))
    note = dict(id=1, author=dict(id=8, username="lee"), body="What happens if the file shrinks?",
                created_at="2026-05-14T00:00:00Z", updated_at="2026-05-14T00:00:00Z",
                system=False, resolvable=True, resolved=False, noteable_id=100, noteable_type="MergeRequest",
                position=dict(base_sha=refs["baseSha"], start_sha=refs["startSha"], head_sha=refs["headSha"],
                              old_path="src/editor.rs", new_path="src/editor.rs", new_line=14))
    reply = dict(note, id=2, author=dict(id=7, username="sam"), body="I’ll check the last line.", position=None)
    (home / "threads.json").write_text(json.dumps([dict(id="abc", individual_note=False, notes=[note, reply])]))
    data["project"]["mergeRequests"]["nodes"] = [dict(rows[1], state="merged")]
    (home / "link.json").write_text(json.dumps({"data": data}))
    patch = dict(newPath="src/editor.rs", oldPath="src/editor.rs", renamedFile="false",
                 newFile="false", deletedFile="false", collapsed="false", tooLarge="false",
                 diff="@@ -12,3 +12,4 @@\n fn open(path: &Path) {\n-    jump(0);\n+    let line = saved.get(path).copied().unwrap_or(0);\n+    jump(line);\n }")
    data["project"]["mergeRequest"] = dict(rows[0], diffsOverflow=False,
        diffs=dict(pageInfo={"hasNextPage":False}, nodes=[patch]))
    (home / "diff.json").write_text(json.dumps({"data": data}))


def gitlab_inbox(binary, home):
    gitlab_fixture(home)
    with session([binary], home) as (fd, _, data):
        data = completed(fd, data, lambda d: "MR" in header(d, target=3))
        assert "!42" in header(data, target=4)
        assert "Mentioned" in header(data,target=3),header(data,target=3)
        assert "Approve:" not in data.decode(errors="replace")
        data += step(fd,b"i")
        assert "Approve: yes" in "\n".join(header(data,target=n) for n in range(1,37))
        data += step(fd,b"\x1b")
        data += step(fd, DOWN)
        assert "Retry interrupted downloads" in header(data, target=4)
        data += step(fd, b"\r")
        assert "Retry interrupted downloads" in header(data, target=4)
        os.write(fd, b"q")
    link = "https://gitlab.com/studio/tools/editor/-/merge_requests/41"
    with session([binary, "open", link], home) as (fd, _, data):
        data = completed(fd, data, lambda d: "merged" in header(d, target=3))
        assert "Linked merge request" in header(data)
        assert "Retry interrupted downloads" in header(data, target=4)
        assert "!42" not in header(data, target=4)
        data += step(fd, b"\x1b")
        data = completed(fd, data, lambda d: "!42" in header(d, target=4))
        assert "Merge requests" in header(data)
        os.write(fd, b"q")
    (home / "page.json").unlink()
    with session([binary, "--gitlab", "sam", "studio/tools/editor"], home) as (fd, _, data):
        data = completed(fd, data, lambda d: "Stale" in header(d, target=2))
        assert "!42" in header(data, target=4)
        data += step(fd, b"\r")
        data = completed(fd, data, lambda d: b"jump(line)" in d)
        assert "!42" in header(data)
        data += step(fd, b"\x1b")
        completed(fd, data, lambda d: "Merge requests" in header(d))
        os.write(fd, b"q")


def gitlab_review(binary, home):
    gitlab_fixture(home)
    cli = home / "glab"
    recorder = home / "record.py"
    recorder.write_text("""
import json, sys
from pathlib import Path
home = Path.home()
endpoint = sys.argv[1]
payload = json.load(sys.stdin)
with (home / "requests").open("a") as log:
    print(json.dumps([endpoint, payload]), file=log)
file = home / "threads.json"
threads = json.loads(file.read_text())
note = dict(threads[0]["notes"][1], id=sum(len(t["notes"]) for t in threads)+1,
            body=payload["body"], position=payload.get("position"))
if endpoint.endswith("/discussions"):
    result = dict(id="new", individual_note=False, notes=[note])
    threads.append(result)
else:
    assert endpoint.endswith("/discussions/abc/notes")
    threads[0]["notes"].append(note)
    result = note
file.write_text(json.dumps(threads))
print(json.dumps(result))
""")
    cli.write_text(cli.read_text().replace('case "$*" in',f'''case "$*" in
"api --hostname gitlab.com --method POST --input - projects/9/merge_requests/42/"*)
    exec "{sys.executable}" -I "$HOME/record.py" "$8";;'''))
    def open_diff(fd, initial, mouse=False):
        data = completed(fd, initial, lambda d: any("!42" in header(d, target=n)[:10] for n in range(4,7)))
        row=next(n for n in range(4,7) if "!42" in header(data, target=n)[:10])
        if mouse:
            click=f"\x1b[<0;20;{row}M".encode()
            if row!=4:
                data+=step(fd,click)
            data+=step(fd,click)
        else:
            for _ in range(row-4):
                data+=step(fd,DOWN)
            data+=step(fd,b"\r")
        return completed(fd, data, lambda d: b"jump(line)" in d)
    def annotate(fd, key, body):
        step(fd, key)
        paste(fd, body)
        step(fd, b"\x13")
    with session([binary],home) as (fd,_,data):
        open_diff(fd,data)
        step(fd,DOWN)
        annotate(fd,b"c",b"Check removed line")
        annotate(fd,b"n",b"Private reminder")
        os.write(fd,b"q")
    cli.rename(home/"offline")
    with session([binary,"resume","1"],home) as (fd,_,data):
        assert b"jump(line)" in data
        step(fd,DOWN)
        annotate(fd,b"c",b"Keep this local")
        os.write(fd,b"q")
    (home/"offline").rename(cli)
    with session([binary],home) as (fd,_,data):
        open_diff(fd,data,True)
        completed(fd,step(fd,b"P"),lambda d: b"42#note_2" in d or "Discussions updated" in header(d,target=2))
        command(fd,b"exclude 3")
        data=command(fd,b"threads")
        data=completed(fd,data,lambda d:b"Select thread" in d)
        assert b"42#note_2" not in data
        assert b"42#note_2" in step(fd,b"i")
        step(fd,b"\x1b")
        step(fd,b"\r")
        assert b"Select thread" in step(fd,b"\x1b")
        step(fd,b"r")
        paste(fd,b"Covered in the next test")
        step(fd,b"\x13")
        preview=command(fd,b"submit")
        completed(fd,preview,lambda d: "Discussions updated" in header(d,target=2))
        palette_action(fd,b"comment only")
        assert not (home/"requests").exists()
        os.write(fd,b"\x1b[19~")
        receive(fd,b"Reviewed")
        os.write(fd,b"q")
    sent=list(map(json.loads,(home/"requests").read_text().splitlines()))
    assert len(sent)==2, sent
    endpoint, payload=sent[0]
    assert endpoint.endswith("/discussions") and payload["body"]=="Check removed line"
    assert payload["position"]==dict(position_type="text",old_path="src/editor.rs",new_path="src/editor.rs",
                                     old_line=13,base_sha="a"*40,start_sha="b"*40,head_sha="c"*40)
    assert sent[1]==["projects/9/merge_requests/42/discussions/abc/notes",{"body":"Covered in the next test"}]
    with sqlite3.connect(next(home.rglob("reviews.sqlite"))) as db:
        state,reviewer,work=db.execute("select state,reviewer,work from reviews").fetchone()
        assert state=="completed" and reviewer=="gitlab:7"
        assert "Private reminder" in work and "Keep this local" in work
        assert [r["outcome"] for r in json.loads(work)["records"]]==[{"Published":"3"},{"Published":"4"}]
    def update(name, transform):
        path = home / name
        data = json.loads(path.read_text())
        transform(data["data"]["project"])
        path.write_text(json.dumps(data))

    def push(project):
        row = (project["mergeRequest"] if "diffs" in project.get("mergeRequest", {})
               else project["mergeRequests"]["nodes"][0])
        row["diffHeadSha"] = row["diffRefs"]["headSha"] = "d" * 40

    for name in ["page.json", "current.json", "diff.json"]:
        update(name, push)
    with session([binary], home) as (fd, _, data):
        completed(fd, data, lambda d: any("New commits" in header(d,target=n) for n in range(4,7)))
        os.write(fd,b"q")
    update("page.json", lambda p: p["mergeRequests"]["nodes"].pop(0))
    update("current.json", lambda p: p["mergeRequests"]["nodes"][0].update(state="merged"))
    with session([binary], home) as (fd, _, data):
        completed(fd, data, lambda d: "!42" not in "".join(header(d,target=i) for i in range(4,7)) and "!41" in header(d,target=4))
        history = command(fd,b"history")
        completed(fd, history, lambda d: b"merged" in d)
        completed(fd, step(fd,b"\r"), lambda d: b"jump(line)" in d)
        os.write(fd,b"q")
    assert len((home/"requests").read_text().splitlines()) == 2


def isolated_config(binary, home):
    file = config(home, "[workspaces.one]\ngithub='sam'\n[workspaces.two]\ngithub='ren'\n")
    helper = home / "gh"
    helper.write_text("#!/bin/sh\necho called >> calls\nexit 1\n")
    helper.chmod(0o700)
    def run(*args):
        return subprocess.run([binary, *args], cwd=home, capture_output=True,
                              env={"HOME": str(home), "PATH": str(home)}, timeout=5)
    assert run("open", "https://github.com/org/ui/pull/1").returncode != 0
    assert run("doctor", "--workspace", "two").returncode == 0
    assert run("config", "show", "--workspace", "one").returncode == 0
    with session([binary, "--workspace", "one", "--demo"], home) as (fd, _, data):
        assert b"Preserve" in data
        step(fd, b"w")
        os.write(fd, b"q")
    assert not (home / "calls").exists()
    file.write_text("token='synthetic-secret'")
    invalid = run("config", "validate")
    assert invalid.returncode != 0 and b"synthetic-secret" not in invalid.stderr


def review_navigation(binary, home):
    with session([binary, "--demo"], home) as (fd, process, _):
        assert b"editor.rs" in step(fd, b"\r")
        for layout in ("unified", "split"):
            if layout == "split":
                assert b"Before" in step(fd, b"D")
            samples = []
            for key in [DOWN, UP] * 50:
                start = time.perf_counter_ns()
                data = step(fd, key)
                samples.append(((time.perf_counter_ns()-start)/1e6, len(data)))
            ms, sizes = map(sorted, zip(*samples))
            print(layout, "movement p95 ms/bytes:", round(ms[94], 3), sizes[94])
            assert sizes[94] <= 1024
        step(fd, DOWN)
        step(fd, b"\x1b[D")
        assert b"saved" in step(fd, b"\x1b[C")
        assert b"update" in step(fd, b"\x1b[1;2B")
        # Esc clears the original row. The endpoint keeps its highlight.
        assert b"saved.get" in step(fd, b"\x1b")
        assert b"[+]" in step(fd, b"Z")
        assert b"update" in step(fd, b"Z")
        for width in (60, 120):
            fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 24, width, 0, 0))
            process.send_signal(signal.SIGWINCH)
            frame = receive(fd, FRAME)
            assert (b"Before" in frame) == (width == 120)
        step(fd, b"\x06")
        for key in b"update":
            step(fd, bytes([key]))
        matches = step(fd, b"\r")
        assert b"Esc" in matches and b"Return" in matches, matches[:270]
        step(fd, b"\x1b")
        step(fd, b"e")
        assert b"CHANGELOG" in step(fd, DOWN)
        assert b"CHANGELOG" in step(fd, b"\r")
        os.write(fd, b"q")


def remember_split(binary, home):
    args = [binary, "--demo"]
    with session(args, home) as (fd, _, data):
        headers[fd]=bytearray(data)
        assert header(data).rstrip().endswith("[Ctrl+P] Commands")
        assert b"Commands" in step(fd,b"\x1b[<0;116;1M")
        step(fd,b"\x1b")
        step(fd, b"\r")
        palette_action(fd,b"list review tabs")
        assert any("No unfinished reviews" in header(headers[fd],target=y) for y in range(1,37))
        step(fd,b"\x1b")
        step(fd,b"e")
        step(fd,DOWN)
        assert "Open src/editor.rs" in header(headers[fd],target=3)
        palette_action(fd,b"jump to file or revision")
        for ch in b"change":
            step(fd,bytes([ch]))
        assert any("CHANGELOG.md" in header(headers[fd],target=y) for y in range(12,26))
        step(fd,b"\x1b")
        assert "Open src/editor.rs" in header(headers[fd],target=3)
        palette_action(fd,b"jump to file or revision")
        step(fd,DOWN)
        step(fd,b"\r")
        assert "CHANGELOG.md" in header(headers[fd],target=3)
        palette_action(fd,b"jump to file or revision")
        step(fd,b"\r")
        del headers[fd]
        step(fd, b"c")
        paste(fd, b"unified draft")
        step(fd, b"\x13")
        step(fd, b"\x1b")
        step(fd, DOWN)
        step(fd, b"\r")
        step(fd, b"c")
        paste(fd, b"second draft")
        step(fd, b"\x13")
        os.write(fd, b"q")
    # Resume uses workspace preferences. The demo launcher has its own settings.
    other = [binary, "resume", "2"]
    with session(other, home) as (fd, _, data):
        headers[fd]=bytearray(data)
        assert "[<] Local 2 / Unpublished / #407 [>]" in header(data),header(data)
        def rows():
            return [header(headers[fd], target=y) for y in range(1,37)]
        palette_action(fd,b"list review tabs")
        assert any("Review tabs" in line for line in rows())
        assert any("▶" in line and "#407" in line and "current" in line for line in rows())
        step(fd,b"x")
        assert any("No matching" in line for line in rows())
        step(fd,b"\x1b")
        assert "Local 2" in header(headers[fd])
        palette_action(fd,b"list review tabs")
        for key in (b"4",b"1",b"8",b"\r"):
            step(fd,key)
        assert "Local 1" in header(headers[fd])
        palette_action(fd,b"list review tabs")
        y,line=next((y,line) for y,line in enumerate(rows(),1) if "#407" in line and y>1)
        step(fd,f"\x1b[<0;{line.index('#407')+1};{y}M".encode())
        assert "Local 2" in header(headers[fd])
        for key, expected in [(b"<","Local 1"),(b">","Local 2"),(b"\x02","Local 1"),(b"\x0e","Local 2")]:
            step(fd,key)
            assert expected in header(headers[fd]),header(headers[fd])
        for shortcut, expected in [("[<]", "Local 1"), ("[>]", "Local 2")]:
            x=header(headers[fd]).index(shortcut)+2
            step(fd,f"\x1b[<0;{x};1M".encode())
            assert expected in header(headers[fd]),header(headers[fd])
        del headers[fd]
        assert b"Before" in step(fd, b"D")
        os.write(fd, b"q")
    with session(other, home, 72) as (fd, _, start):
        assert b"Before" not in start
        os.write(fd, b"q")
    with session([binary, "resume", "1"], home) as (fd, _, start):
        assert b"Before" in start and b"After" in start
        step(fd, b"D")
        os.write(fd, b"q")
    with session(other, home) as (fd, _, start):
        assert b"Before" not in start
        os.write(fd, b"q")


def disconnected(binary, home):
    base, head = "a"*40, "b"*40
    path = home / ".local/state/rednib/default/offline/sam/org/ui/42"
    path.mkdir(parents=True)
    patch = dict(filename="src/new.rs", previous_filename="src/old.rs", status="renamed",
                 additions=1, deletions=1, patch="@@ -1 +1 @@\n-removed\n+added")
    diff = dict(pins=dict(base=base, head=head, target=base), files=[patch], truncated=False)
    pull = dict(id=999, number=42, repo="org/ui", title="Move source", revision=head)
    saved = dict(pull=pull, diff=diff, trees={}, history=None, missing=[],
                 files={base: {"src/old.rs": "removed\nOriginalContext\n"},
                        head: {"src/new.rs": "added\nNewContext\n"}})
    (path / f"{head}.json").write_text(json.dumps(saved))
    with session([binary, "offline", "sam", "org/ui", "42", head], home) as (fd, _, data):
        assert b"Offline" in data and b"#42" in data
        headers[fd] = bytearray(data)
        assert b"removed" in step(fd, b"\r")
        for side, expected in [(b"before", b"OriginalContext"), (b"after", b"NewContext")]:
            for ch in b":full " + side:
                step(fd, bytes([ch]))
            os.write(fd, b"\r")
            receive(fd, expected)
            os.write(fd, b"\x1b")
            while "Returned to pinned view" not in header(headers[fd], target=2):
                receive(fd, FRAME)
        del headers[fd]
        os.write(fd, b"q")


def palette_action(fd, text):
    step(fd, b"\x10")
    for ch in text:
        step(fd, bytes([ch]))
    return step(fd, b"\r")


def command(fd, text):
    for ch in b":" + text:
        step(fd, bytes([ch]))
    return step(fd, b"\r")


def paste(fd, text):
    return step(fd, b"\x1b[200~" + text + b"\x1b[201~")


def narrow_review(binary, home):
    for width in (64,79,80,95,96,120):
        with session([binary,"--demo"],home,width=width,height=24,mono=True) as (fd,_,data):
            headers[fd]=bytearray(data)
            step(fd,b"\r")
            def screen():
                return "\n".join(header(headers[fd],width,y) for y in range(1,25))
            assert ("CHANGELOG.md" in screen())==(width>=96),screen()
            step(fd,b"e")
            assert "CHANGELOG.md" in screen(),screen()
            step(fd,b"\r")
            step(fd,b"D")
            assert ("Before" in screen() and "After" in screen())==(width>=80),screen()
            step(fd,b"D")
            del headers[fd]
            os.write(fd,b"q")

def range_note(binary, home):
    with session([binary, "--demo"], home, 140) as (fd, _, data):
        headers[fd] = bytearray(data)
        # Select backwards across an After-only insertion in the Before pane.
        for key in [b"\r", b"D", b"\x1b[D", DOWN, b"\x1b[1;2A", b"n"]:
            step(fd, key)
        title = header(headers[fd], 140, 8)
        assert "Private note" in title and "Before" in title and "12-13" in title, title
        paste(fd, b"Check these two lines")
        step(fd, b"\x13")
        del headers[fd]
        os.write(fd, b"q")
    with sqlite3.connect(home / ".local/state/rednib/default/reviews.sqlite") as db:
        work = json.loads(db.execute("SELECT work FROM reviews").fetchone()[0])
        note, = work["items"]
        anchor = note["original"]
        assert note["destination"] == "Note"
        assert (anchor["side"], anchor["first"], anchor["last"]) == ("Before", 12, 13)
        assert anchor["source"] == "    // Prepare the next step\n    update();", anchor


def split_annotations(binary, home):
    with session([binary, "--demo"], home, 140) as (fd, _, data):
        headers[fd] = bytearray(data)
        step(fd, b"\r")
        step(fd, b"D")
        divider = header(headers[fd], 140, 3).rindex("│")
        for key, label, right in [(b"c", "1 review draft", True), (b"n", "1 note", False)]:
            step(fd, key)
            paste(fd, b"local text")
            step(fd, b"\x13")
            line = header(headers[fd], 140, 5)
            assert line[divider] == "│" and label in line, line
            assert (line.index(label) > divider) == right, line
            assert (line.index("[Enter]") > divider) == right, line
            step(fd, f"\x1b[<0;{line.index(label)+1};5M".encode())
            assert "local text" in header(headers[fd], 140, 7)
            assert (header(headers[fd],140,7).index("local text") > divider) == right
            step(fd, b"\x1b")
            step(fd, b"\x1b[D")
        del headers[fd]
        os.write(fd, b"q")


def editor_navigation(binary, home):
    with session([binary, "--demo"], home, 40) as (fd, _, data):
        headers[fd] = bytearray(data)
        step(fd, b"\r")
        step(fd, DOWN)
        step(fd, b"c")
        assert "saved.get" in header(headers[fd], 40, 6)
        assert "Review draft" in header(headers[fd], 40, 8)
        assert "Ask AI" in header(headers[fd], 40, 12),header(headers[fd],40,12)
        assert "Save draft" in header(headers[fd], 40, 13)
        paste(fd, b"content")
        assert b"Commands" in step(fd, b"\x10")
        step(fd, b"\x1b")
        title = header(headers[fd], 40)
        assert "#418" in title and "Local" in title, title
        def click(row, label):
            line = header(headers[fd], 40, row)
            assert label in line, line
            step(fd, f"\x1b[<0;{line.index(label)+1};{row}M".encode())
        click(12,"Ask AI")
        assert "Save for later" in header(headers[fd],40,13)
        click(12,"Private note")
        assert "Save private note" in header(headers[fd],40,13)
        click(12,"Draft")
        assert "content" in header(headers[fd],40,9)
        click(14, "Preview")
        click(13, "Return")
        click(13, "Save")
        step(fd, b"\r")
        assert "Review draft" in header(headers[fd], 40, 9)
        click(13, "Back")
        del headers[fd]
        os.write(fd, b"q")
    with session([binary, "resume", "1"], home) as (fd, _, data):
        headers[fd] = bytearray(data)
        before = header(data, target=3)
        assert "13-13" in before, before
        step(fd, b"\x1b")
        step(fd, b"\r")
        assert header(headers[fd], target=3) == before
        del headers[fd]
        os.write(fd, b"q")


def annotation_hints(binary, home):
    def row(y):
        return header(headers[fd], 140, y)
    def choose(direction, confirm=b"\r"):
        palette_action(fd, b"annotation hints")
        assert "Annotation hints" in row(14), row(14)
        step(fd, direction)
        step(fd, confirm)
    with session([binary, "--demo"], home, 140) as (fd, _, data):
        headers[fd] = bytearray(data)
        step(fd, b"\r")
        for key, text in [(b"c", b"public"), (b"n", b"first"), (b"n", b"second")]:
            step(fd, key)
            paste(fd, text)
            step(fd, b"\x13")
        assert "1 review draft" in row(5) and "2 notes" in row(5)
        choose(UP, b"\x1b")
        assert "2 notes" in row(5)
        choose(UP)
        assert " ▶ ● " in row(4) and "saved.get" in row(5)
        step(fd, DOWN)
        assert "●" in row(4) and "saved.get" in row(5)
        step(fd, UP)
        step(fd, b"\r")
        assert "Notes 2" in row(5)
        step(fd, b"\x1b")
        choose(DOWN)
        choose(DOWN)
        assert "public" in row(5) and "2 notes" in row(6) and "saved.get" in row(7)
        assert "first" not in row(6) and "[Enter]" not in row(6)
        choose(DOWN)
        assert "public" in row(5) and "first" in row(6) and "second" in row(7)
        assert "saved.get" in row(8)
        step(fd, b"D")
        step(fd, DOWN)
        assert row(7).index("second") > row(7).index("│", 26)
        step(fd, f"\x1b[<0;{row(7).index('second')+1};7M".encode())
        assert "2/2" in row(6) and "second" in row(7)
        step(fd, b"\x1b")
        del headers[fd]
        os.write(fd, b"q")
    with session([binary, "--demo"], home, 140) as (fd, _, data):
        headers[fd] = bytearray(data)
        palette_action(fd, b"annotation hints")
        assert "One line per item  (current)" in row(18), row(18)
        step(fd, b"\x1b[<0;56;15M")
        step(fd, b"\r")
        assert "let line =" in row(5) and "saved.get" in row(6), (row(5),row(6))
        del headers[fd]
        os.write(fd, b"q")


def inline_groups(binary, home):
    with session([binary, "--demo"], home, 140) as (fd, _, data):
        headers[fd] = bytearray(data)
        step(fd, b"\r")
        step(fd, b"D")
        def line(y):
            return header(headers[fd], 140, y)
        def click(y, label):
            step(fd, f"\x1b[<0;{line(y).index(label)+1};{y}M".encode())
        for key, text in [(b"c", b"public"), (b"n", b"first"), (b"n", b"second")]:
            step(fd, key)
            paste(fd, text)
            step(fd, b"\x13")
        assert "1 review draft" in line(5) and "2 notes" in line(5), line(5)
        assert "second" not in line(5) and "let line =" in line(6) and "saved.get" in line(7)
        click(5, "2 notes")
        step(fd, DOWN)
        assert "Notes 2" in line(5) and "2/2" in line(6) and "second" in line(7), line(5)
        def check_spacing():
            for y in (8, 9):
                assert not line(y).rsplit("│", 2)[1].strip(), line(y)
            assert "Back" in line(10) and "let line =" in line(12) and "saved.get" in line(13), line(10)
        assert "Drafts 1" in line(5)
        check_spacing()
        click(5, "Draft")
        assert "public" in line(7)
        check_spacing()
        step(fd, b"\x1b[C")
        assert "second" in line(7)
        step(fd, DOWN)
        assert "first" in line(7)
        click(11, "Item")
        assert "second" in line(7)
        step(fd, b"\x1b")
        assert "Prepare" in line(4) and "2 notes" in line(5)
        del headers[fd]
        os.write(fd, b"q")


def multiline_editor(fd):
    step(fd,b"\x15")
    paste(fd,"é界\n🦀è".encode())
    for key in (b"\x1b[H",b"\x1b[C",UP,DOWN,b"\x1b[1;2D",b"\x10",b"\x1b",b"Z",b"\x1a",b"\x19",b"\x1b[F"):
        step(fd,key)
    assert any("Zè" in header(headers[fd],target=y) for y in range(1,37))


def editor_parity(binary, home, preset):
    config(home, f'[keyboard]\npreset="{preset}"\n')
    with session([binary,"--demo"],home,80,height=24) as (fd,_,data):
        headers[fd]=bytearray(data)
        step(fd,b"\r")
        for key in (b"c",b"n",b"a"):
            step(fd,key)
            multiline_editor(fd)
            step(fd,b"\x13")
        palette_action(fd,b"comment only")
        palette_action(fd,b"draft summary with ai")
        step(fd,b"e")
        multiline_editor(fd)
        step(fd,b"\x13")
        step(fd,b"\x1b")
        del headers[fd]
        os.write(fd,b"q")
    with sqlite3.connect(next(home.rglob("reviews.sqlite"))) as db:
        work=json.loads(db.execute("select work from reviews").fetchone()[0])
        assert [i["text"] for i in work["items"]]==["é界\nZè"]*3,work["items"]

def low_color_editor(binary, home, preset, theme):
    config(home, f'theme="{theme}"\nmouse=false\n[keyboard]\npreset="{preset}"\n')
    with session([binary, "--demo"], home) as (fd, proc, data):
        data += step(fd, b"\r")
        data += step(fd, b"D")
        assert b"Before" in data
        data += step(fd, b"c")
        data += step(fd, b"\x1b[200~Check-fallback\x1b[201~")
        for height, width in [(15, 48), (36, 120)]:
            fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", height, width, 0, 0))
            proc.send_signal(signal.SIGWINCH)
            resized = completed(fd, b"", lambda frame: b"Check-fallback" in frame)
            assert (b"Before" in resized) == (width == 120)
            data += resized
        data += step(fd, b"\x10")
        data += step(fd, b"\x1b")
        data += step(fd, b"!")
        data += step(fd, b"\x13")
        assert b"?1006h" not in data
        assert not re.search(rb"\x1b\[[0-9;]*(?:38|48);(?:2|5);", data)
        if theme == "ascii":
            assert data.isascii(), set(data.decode()) - set(map(chr, range(128)))
        os.write(fd, b"q")
    exported = subprocess.check_output([binary, "export", "1"], env={"HOME": str(home)})
    assert exported.count(b"Check-fallback!") == 1


def vim_palette(binary, home):
    config(home, '[keyboard]\npreset="vim"\n')
    with session([binary, "--demo"], home) as (fd, _, data):
        headers[fd] = bytearray(data)
        step(fd, b"\r")
        step(fd, b"c")
        paste(fd, b"first")
        paste(fd, b"-second")
        step(fd, b"\x01")
        step(fd, b"\x10")
        paste(fd, b"ignored")
        step(fd, b"\x1b")
        assert "⟦first-second⟧" in header(headers[fd], target=6)
        step(fd, b"\x10")
        for key in b"undo\r":
            step(fd, bytes([key]))
        assert "first▏" in header(headers[fd], target=6)
        step(fd, b"\x1b")
        paste(fd, b"ignored")
        step(fd, b"\x13")
        del headers[fd]
        os.write(fd, b"q")
    text = subprocess.check_output([binary, "export", "1"], env={"HOME": str(home)})
    assert b"first" in text and b"ignored" not in text and b"second" not in text


def saved_edit(binary, home):
    with session([binary, "--demo"], home) as (fd, _, _):
        step(fd, b"\r")
        step(fd, b"c")
        paste(fd, b"base")
        step(fd, b"\x13")
        command(fd, b"edit 1")
        paste(fd, b"-older")
        step(fd, b"\x1b")
        os.write(fd, b"q")
    with session([binary, "resume", "1"], home) as (fd, _, _):
        command(fd, b"edit 1")
        paste(fd, b"-newer")
        step(fd, b"\x13")
        os.write(fd, b"q")
    with sqlite3.connect(home / ".local/state/rednib/default/reviews.sqlite") as db:
        work = json.loads(db.execute("SELECT work FROM reviews").fetchone()[0])
        assert work["items"][0]["text"] == "base-older-newer" and not work["unfinished"]


def placement(binary, home):
    with session([binary, "--demo"], home) as (fd, _, data):
        headers[fd] = bytearray(data)
        for key in [b"\r", b"S", b"\x01"]:
            step(fd, key)
        paste(fd, b"new")
        step(fd, b"\x13")
        step(fd, DOWN)
        command(fd, b"relocate 1")
        command(fd, b"edit 1")
        step(fd, b"\x1bOQ")
        assert "13-13" in header(headers[fd], target=6)
        assert "saved.get" in header(headers[fd], target=7)
        paste(fd, b"ignored")
        for key in [b"a", b"\x1b", b"\x13"]:
            step(fd, key)
        del headers[fd]
        os.write(fd, b"q")
    exported = subprocess.check_output([binary, "export", "1", "--excerpts"], env={"HOME": str(home)})
    assert b"saved.get" in exported and b"ignored" not in exported and b"13-13" in exported


def shared_review(binary, home):
    args = [binary, "--demo"]
    with session(args, home) as (a, _, initial), session(args, home) as (b, _, second):
        headers[a] = bytearray(initial)
        headers[b] = bytearray(second)
        step(a, b"\r")
        step(b, b"\r")
        step(b, b"c")
        paste(b, b"from second terminal")
        step(b, b"\x13")
        while "1 review draft" not in header(headers[a], target=5):
            receive(a, FRAME)
        step(a, b"\r")
        assert any("from second terminal" in header(headers[a], target=i) for i in range(5, 11))
        command(b,b"edit 1")
        step(b,b"\x01")
        paste(b,b"updated while reading")
        step(b,b"\x13")
        while not any("updated while reading" in header(headers[a],target=i) for i in range(5,11)):
            receive(a,FRAME)
        step(a, b"\x1b")
        step(a, b"n")
        assert any("Private note" in header(headers[a], target=i) for i in range(5, 11))
        step(b, b"I")
        paste(a, b"private from first")
        paste(b, b"instruction from second")
        step(a,b"\x13")
        step(b,b"\x13")
        for fd in (a,b):
            while not all(any(label in header(headers[fd],target=i) for i in range(5,9))
                          for label in ("1 note","1 question")):
                receive(fd, FRAME)
        step(a, b"R")
        receive(b, "✓".encode())
        for fd, text in ((a,b"first revision"),(b,b"parallel revision")):
            command(fd,b"edit 1")
            step(fd,b"\x01")
            paste(fd,text)
        step(a,b"\x13")
        step(b,b"\x13")
        assert "Conflict" in header(headers[b], target=2), header(headers[b],target=2)
        assert "Compare edits" in header(headers[b],target=2)
        palette_action(b,b"compare edits")
        conflict="\n".join(header(headers[b],target=y) for y in range(1,37))
        assert "first revision" in conflict and "parallel revision" in conflict,conflict
        step(b,b"\x1b")
        with sqlite3.connect(next(home.rglob("reviews.sqlite"))) as db:
            work=json.loads(db.execute("select work from reviews").fetchone()[0])
            assert work["items"][0]["text"]=="first revision"
            assert work["unfinished"][0][1]["text"]=="parallel revision"
            assert work["unfinished"][0][1]["original"] == work["items"][0]["original"]
        del headers[a]
        del headers[b]
        os.write(b, b"q")
        os.write(a, b"q")
    with session([binary,"resume","1"],home) as (fd,_,data):
        assert "Conflict / Compare edits" in header(data),header(data)
        command(fd,b"draft 1")
        step(fd,b"\x13")
        command(fd,b"complete --confirm")
        os.write(fd,b"q")
    with session([binary,"resume","1"],home) as (fd,_,data):
        assert "Read-only 1 / Completed" in header(data),header(data)
        os.write(fd,b"q")


def failed_autosave(binary, home):
    import sqlite3
    from contextlib import closing

    def snapshot(db):
        return db.execute("SELECT reviewer,source,work,version FROM reviews WHERE id=1").fetchone()

    with session([binary, "--demo"], home, crash=True) as (fd, process, _):
        step(fd, b"\r")
        step(fd, b"c")
        paste(fd, b"Committed feedback")
        step(fd, b"\x13")
        step(fd, DOWN)
        step(fd, b"n")
        path = next(home.rglob("reviews.sqlite"))
        with closing(sqlite3.connect(path)) as db:
            db.execute("BEGIN IMMEDIATE")
            before = snapshot(db)
            assert json.loads(before[2])["items"][0]["text"] == "Committed feedback"
            paste(fd, b"Private revision\nsecond line")
            error = completed(fd, b"", lambda data: b"Unsaved" in data)
            assert b"retry" in error and b"rescue" in error, error[-400:]
            assert snapshot(db) == before
            db.rollback()
            step(fd, b"\x13")
            committed = snapshot(db)
            items = json.loads(committed[2])["items"]
            assert [item["text"] for item in items] == ["Committed feedback", "Private revision\nsecond line"]
            assert items[1]["destination"] == "Note"
            process.kill()
    # Interrupt an uncommitted schema change in a separate SQLite writer.
    with subprocess.Popen([sys.executable, "-I", "-c", """
import sqlite3, sys
db = sqlite3.connect(sys.argv[1])
db.executescript('BEGIN IMMEDIATE; ALTER TABLE reviews RENAME TO interrupted; PRAGMA user_version=99;')
print("ready", flush=True)
sys.stdin.read()
""", path], stdin=subprocess.PIPE, stdout=subprocess.PIPE) as writer:
        try:
            assert select.select([writer.stdout], [], [], 5)[0]
            assert writer.stdout.readline() == b"ready\n"
        finally:
            writer.kill()
    with closing(sqlite3.connect(path)) as db:
        assert db.execute("PRAGMA integrity_check").fetchone() == ("ok",)
        assert snapshot(db) == committed
    with session([binary, "resume", "1"], home) as (fd, _, data):
        assert "Local 1" in header(data), header(data)
        os.write(fd, b"q")
    exported = subprocess.check_output([binary, "export", "1"], env={"HOME": str(home)})
    assert exported.count(b"Committed feedback") == 1 and b"Private revision" not in exported


def displaced(binary, home):
    with session([binary, "--demo"], home) as (fd, proc, _):
        step(fd, b"\r")
        step(fd, b"c")
        with session([binary, "resume", "1"], home) as (other, _, _):
            command(other, b"takeover")
            paste(fd, b"recover-on-exit")
            step(fd, b"\x13")
            proc.send_signal(signal.SIGHUP)
            os.write(other, b"q")
    rescue, = home.glob("rednib-rescue-*.txt")
    assert rescue.stat().st_mode & 0o777 == 0o600
    assert rescue.read_text() == "recover-on-exit"


def external_edit(binary, home):
    config(home, """[workspace]
draft_editor = ["/bin/sh", "-c", 'echo external > "$1"', "editor"]
""")
    with session([binary, "--demo"], home) as (fd, _, _):
        step(fd, b"\r")
        step(fd, b"c")
        step(fd, b"\x05")
        step(fd, b"\x13")
        os.write(fd, b"q")
    assert b"external" in subprocess.check_output([binary, "export", "1"], env={"HOME": str(home)})


def paused_agent_review(binary, home):
    skill = home / ".config/opencode/skills/review"
    skill.mkdir(parents=True)
    (skill / "SKILL.md").write_text("Review error handling.")
    config(home, "[workspace.overrides.'demo/editor'.review]\nskills=['review']")
    with session([binary, "--demo"], home) as (fd, _, data):
        headers[fd] = bytearray(data)
        def row(y):
            return header(headers[fd], target=y).split("│")[0].rstrip()
        for key in (b" ", DOWN, b" ", b"A", b"d", b"p", b"\r"):
            step(fd, key)
        assert "Paused" in row(3) and "Paused" in row(4)
        (skill / "tool.sh").write_text("exit 1")
        palette_action(fd, b"resume agent queue")
        assert "Skipped" in row(3) and "Reviewing" in row(4), (row(3),row(4))
        palette_action(fd, b"cancel agent review")
        assert "Incomplete" in row(4), row(4)
        del headers[fd]
        os.write(fd, b"q")


def exit_test_process(binary, home):
    args = [binary, "--exact", "quit_with_active_review", "--nocapture"]
    with tempfile.TemporaryDirectory() as isolated:
        inline_assessment(args,Path(isolated),exit_test=True)
    with session(args, home, exit_test=True) as (fd, _, _):
        step(fd,b"\x10")
        step(fd,DOWN)
        result=paste(fd,b"start agent review")
        assert b"Search" in result
        step(fd,b"\x1b")
        palette_action(fd,b"review skill recommendations")
        paste(fd,b"ignored")
        step(fd,b"/")
        paste(fd,b"parser")
        step(fd,b"\x1b")
        step(fd,b"\x1b")
        with session(args, home, exit_test=True) as (other, _, _):
            os.write(other, b"q")
        for key in (b"A", b"\r", b"q"):
            step(fd, key)
        paste(fd, b"ignored")
        os.write(fd, b"c")
    with session(args, home, exit_test=True) as (fd, _, _):
        palette_action(fd,b"discard interrupted review")
        os.write(fd,b"q")
    database=next(Path(home).rglob("queue.sqlite"))
    with session(args,home,exit_test=True) as (fd,_,data):
        headers[fd]=bytearray(data)
        def fail_writes(enable):
            with sqlite3.connect(database) as db:
                db.execute("CREATE TRIGGER denied BEFORE INSERT ON pending BEGIN SELECT RAISE(ABORT,'fixture'); END" if enable else "DROP TRIGGER denied")
            db.close()
        fail_writes(True)
        step(fd,b"A")
        step(fd,b"\r")
        assert "Could not persist intent" in header(headers[fd],target=2)
        for key in (b" ",DOWN,b" ",b"A",b"p",b"\r"):
            step(fd,key)
        assert "Reviewing" not in header(headers[fd],target=3)
        fail_writes(False)
        step(fd,b"\r")
        assert "Paused" in header(headers[fd],target=3)
        fail_writes(True)
        # Resume while writes fail. The queue checkpoint fails before the
        # first response. No palette typing races a second streamed finding.
        palette_action(fd,b"resume agent queue")
        assert "Could not save queue" in header(headers[fd],target=2)
        while "Could not save partial" not in header(headers[fd],target=2):
            receive(fd,FRAME)
        fail_writes(False)
        del headers[fd]
        os.write(fd,b"qc")


def interrupted_question(binary, home, edited=False):
    with session([binary,"--demo"],home,crash=True) as (fd,process,data):
        headers[fd]=bytearray(data)
        def screen():
            return "\n".join(header(headers[fd],target=i) for i in range(7,31))
        for key in (b"\r",DOWN,b"I"):
            step(fd,key)
        paste(fd,b"Is missing input covered?")
        step(fd,b"\x1bOS")
        while "Answer 1" not in screen():
            receive(fd,FRAME)
        for key in (b"f",b"W",b"h",b"y",b"?",b"\r"):
            step(fd,key)
        assert "Investigating" in screen(),screen()
        process.kill()
        del headers[fd]
    if edited:
        # Simulate a saved edit from a peer while this terminal is down.
        with sqlite3.connect(next(home.rglob("reviews.sqlite"))) as db:
            work=json.loads(db.execute("select work from reviews").fetchone()[0])
            work["items"][0]["text"]="What happens on timeout?"
            db.execute("update reviews set work=?,version=version+1",(json.dumps(work),))
    with session([binary,"--demo"],home) as (fd,_,data):
        headers[fd]=bytearray(data)
        step(fd,b"\r")
        palette_action(fd,b"review questions")
        if edited:
            assert "What happens on timeout?" in screen()
            step(fd,DOWN)
            assert "Earlier question" in screen() and "Follow-up: Why?" in screen(),screen()
            step(fd,b"r")
            assert "Investigating" not in screen()
            step(fd,b"x")
            assert "What happens on timeout?" in screen() and "Why?" not in screen()
            step(fd,b"\x1b")
            del headers[fd]
            os.write(fd,b"q")
            return
        assert "Unfinished" in screen() and "Follow-up: Why?" in screen(),screen()
        assert "Answer 1" in screen() and "Answer 2" not in screen()
        step(fd,b"r")
        while "Answer 2" not in screen():
            receive(fd,FRAME)
        assert "Follow-up: Why?" in screen()
        step(fd,b"\x1b")
        del headers[fd]
        os.write(fd,b"q")

def interrupted_queue(binary, home):
    config(home, "[workspace]\nmax_reviews=1\n")
    with session([binary,"--demo"],home,crash=True) as (fd,process,data):
        headers[fd]=bytearray(data)
        for key in (b" ",DOWN,b" ",b"A",b"\r"):
            step(fd,key)
        assert "Queued" in header(headers[fd],target=4)
        step(fd,UP)
        step(fd,b"O")
        def screen():
            return "\n".join(header(headers[fd],target=i) for i in range(1,37))
        while "Release note repeats" not in screen():
            receive(fd,FRAME)
        process.kill()
        del headers[fd]
    # A replacement queued while paused must not erase the partial report.
    with session([binary,"--demo"],home,crash=True) as (fd,process,data):
        headers[fd]=bytearray(data)
        for key in (b" ",b"A",b"p",b"\r"):
            step(fd,key)
        assert "Paused" in header(headers[fd],target=3)
        process.kill()
        del headers[fd]
    with session([binary,"--demo"],home) as (fd,_,data):
        headers[fd]=bytearray(data)
        for y in (3,4):
            assert "Incomplete" in header(headers[fd],target=y),screen()
        palette_action(fd,b"discard interrupted review")
        assert "Incomplete" in header(headers[fd],target=3),screen()
        step(fd,b"O")
        assert "Release note repeats" in screen() and "Reviewing" not in screen()
        step(fd,b"\x1b")
        palette_action(fd,b"discard interrupted review")
        assert "Incomplete" not in header(headers[fd],target=3)
        step(fd,DOWN)
        step(fd,b"A")
        assert "Reviewing" not in screen()
        step(fd,b"\r")
        assert "Reviewing" in header(headers[fd],target=4)
        step(fd,b"q")
        del headers[fd]
        os.write(fd,b"c")


def exit_during_review(binary, home):
    for choice in (b"c", b"w"):
        with session([binary, "--demo"], home) as (fd, _, data):
            headers[fd] = bytearray(data)
            step(fd,b"A")
            step(fd,b"\r")
            step(fd,b"q")
            assert "Cancel agent reviews" in header(headers[fd],target=18)
            step(fd,b"\x1b")
            assert "Reviewing" in header(headers[fd],target=3)
            step(fd,b"q")
            del headers[fd]
            os.write(fd,choice)


def batch_agent_review(binary, home):
    with tempfile.TemporaryDirectory() as scratch:
        interrupted_question(binary,Path(scratch),edited=True)
    with tempfile.TemporaryDirectory() as scratch:
        interrupted_question(binary,Path(scratch))
    with tempfile.TemporaryDirectory() as scratch:
        interrupted_queue(binary,Path(scratch))
    exit_during_review(binary, home)
    with session([binary, "--demo"], home) as (fd, _, data):
        headers[fd] = bytearray(data)
        def row(y):
            return header(headers[fd], target=y)
        def state(y):
            return row(y).split("│")[0].rstrip()
        assert "[Space] Select" in row(36)
        step(fd, b" ")
        assert "[x] #418" in row(3)
        step(fd, b"\x1b")
        assert "[x]" not in row(3)
        step(fd, b"\x1b[<16;10;3M")
        step(fd, b"\x1b[<0;4;4M")
        for key in (DOWN, b" ", DOWN, b" "):
            step(fd, key)
        assert "4 selected" in row(1) and "[A] Review selected" in row(36)
        step(fd, b"A")
        assert any("4 of 4 selected reviews eligible" in row(i) for i in range(10, 26))
        step(fd, b"\x1b")
        assert "4 selected" in row(1) and "Reviewing" not in state(3)
        palette_action(fd, b"start agent review")
        step(fd, b"\r")
        assert all(state(y).endswith("Reviewing…") for y in range(3,6))
        assert state(6).endswith("Queued") and "▶" in state(6)
        step(fd, DOWN)
        while not state(6).endswith("Reviewing…"):
            receive(fd, FRAME)
        assert "▶" in state(7) and "findings" not in state(7)
        while not all(state(y).endswith("2 findings") for y in range(3,7)):
            receive(fd, FRAME)
        for project in ("editor", "api", "sync", "editor"):
            step(fd, UP)
            step(fd, b"O")
            step(fd, DOWN)
            assert f"src/{project}.rs" in row(12), row(12)
            step(fd, b"\x1b")
        assert state(3).endswith("2 findings") and state(4).endswith("2 findings")
        del headers[fd]
        os.write(fd, b"q")
    assert not (home / ".local/state/rednib/default/reviews.sqlite").exists()


def inline_assessment(args, home, exit_test=False):
    for restart in (False, True):
        with session(args, home, exit_test=exit_test) as (fd, _, data):
            headers[fd] = bytearray(data)
            def screen():
                return "\n".join(header(headers[fd],target=y) for y in range(1,37))
            step(fd,b"\r")
            if not restart:
                step(fd,b"A")
                step(fd,b"\r")
                while "2 findings" not in header(headers[fd]):
                    receive(fd,FRAME)
            if "After 12-12" in screen():
                step(fd,DOWN)
            line=header(headers[fd],target=5)
            step(fd,b"\r")
            if restart:
                step(fd,b"\x1b[C")
            assert "Missing input case is untested" in screen(),screen()
            if not restart:
                assert "2 remaining" in screen() and "Investigate" in screen(),screen()
                for key,state in [(b"i","Investigating"),(b"d","Dismissed"),(b"a","Accepted")]:
                    step(fd,key)
                    assert state in screen() and "2 of 2" in screen(),screen()
                assert "1 remaining" in screen() and "Review wording" in screen()
                assert "Blocking" not in screen()
                with sqlite3.connect(next(home.rglob("reviews.sqlite"))) as db:
                    assert not json.loads(db.execute("select work from reviews").fetchone()[0])["items"]
                step(fd,b"w")
                while "Proposed wording" not in screen():
                    receive(fd,FRAME)
                assert "Add to review" in screen()
                step(fd,b"e")
                multiline_editor(fd)
                step(fd,b"\x13")
                step(fd,b"\r")
            assert "Draft added" in screen(),screen()
            step(fd,b"\x1b")
            assert header(headers[fd],target=5)==line
            step(fd,b"O")
            assert "Accepted" in screen() and "Draft added" in screen()
            step(fd,b"\x1b")
            del headers[fd]
            os.write(fd,b"q")
        with sqlite3.connect(next(home.rglob("reviews.sqlite"))) as db:
            work=json.loads(db.execute("select work from reviews").fetchone()[0])
            assert len(work["items"])==1 and not work["records"]


def retained_decision(binary, home, preset="standard"):
    config(home,f'[keyboard]\npreset="{preset}"\n')
    for restart in (False, True):
        with session([binary, "--demo"], home) as (fd, _, data):
            headers[fd] = bytearray(data)
            def row(y):
                return header(headers[fd], target=y)
            step(fd, b"\r")
            if not restart:
                step(fd, b"A")
                step(fd, b"\r")
                while "2 findings" not in row(1):
                    receive(fd, FRAME)
            step(fd, b"O")
            if restart:
                assert "Incomplete" not in row(10) and "Investigating" in row(10), row(10)
                step(fd, DOWN)
                assert "Needs review" in row(10), row(10)
                step(fd, UP)
                step(fd, b"u")
                assert "Needs review" in row(10)
                for key in (b"a",b"w",b"r",b"e"):
                    step(fd,key)
                multiline_editor(fd)
                step(fd,b"\x13")
                def screen():
                    return "\n".join(row(y) for y in range(8,30))
                assert "Proposed wording" in screen() and "Z" in screen(),screen()
                step(fd,b"\r")
                assert "Draft added" in row(10),screen()
                step(fd,b"w")
                assert "Draft added" in row(10)
            else:
                step(fd, b"i")
                assert "Investigating" in row(10)
            step(fd,b"\x1b")
            del headers[fd]
            os.write(fd,b"q")


def summary_approval(binary, home):
    for restart in (False, True):
        with session([binary,"--demo"], home) as (fd, _, data):
            headers[fd] = bytearray(data)
            def screen():
                return "\n".join(header(headers[fd],target=y) for y in range(9,30))
            step(fd,b"\r")
            if not restart:
                step(fd,DOWN)
                for key,text in [(b"n",b"Private context"),(b"c",b"Check empty input.")]:
                    step(fd,key)
                    paste(fd,text)
                    step(fd,b"\x13")
                palette_action(fd,b"comment only")
            else:
                palette_action(fd,b"request changes")
            palette_action(fd,b"draft summary with ai")
            assert "Selected comments: 1" in screen() and "Private context" not in screen(), screen()
            if restart:
                assert "Verdict changed" in screen() and "My latest edit" in screen(),screen()
                step(fd,b"\x1b")
            else:
                step(fd,b"g")
                while "Simulated wording ready" not in screen():
                    receive(fd,FRAME)
                assert "I have feedback" in screen()
                step(fd,b"e")
                paste(fd,b" My latest edit")
                step(fd,b"\x1b")
                step(fd,b"\x13")
            del headers[fd]
            os.write(fd,b"q")

def ask_saved_question(binary, home):
    with session([binary,"--demo"], home) as (fd, _, data):
        headers[fd] = bytearray(data)
        def screen():
            return "\n".join(header(headers[fd], target=y) for y in range(7,30))
        for key in (b"\r", DOWN, b"a"):
            step(fd,key)
        assert any("Ask AI" in header(headers[fd],target=y) for y in range(4,12))
        paste(fd,b"Is the new branch tested?")
        step(fd,b"\x13")
        palette_action(fd,b"review questions")
        assert "Pending" in screen() and "Is the new branch tested?" in screen(), screen()
        assert "Ask this question" in screen()
        step(fd,b"\r")
        assert "Investigating" in screen() and "Cancel" in screen()
        step(fd,b"x")
        assert "Pending" in screen() and "Investigating" not in screen()
        step(fd,b"\r")
        while "Answered" not in screen():
            receive(fd,FRAME)
        assert "Inconclusive" in screen()
        assert "Follow up" in screen() and "View source" in screen()
        for key in (b"\r",b"f",b"?",b"\x1b"):
            step(fd,key)
        assert "Investigating" not in screen() and "Follow-up:" not in screen()
        step(fd,b"g")
        assert "Back to question" in header(headers[fd],target=36)
        step(fd,b"\x1b")
        assert "Answered" in screen()
        for key in (b"f",b"g",b"?",b"\r"):
            step(fd,key)
        while "Answer 2" not in screen():
            receive(fd,FRAME)
        assert "Follow-up: g?" in screen()
        step(fd,b"\x1b")
        assert "Review questions" not in screen()
        del headers[fd]
        os.write(fd,b"q")
    with session([binary,"--demo"],home) as (fd,_,data):
        headers[fd]=bytearray(data)
        step(fd,b"\r")
        palette_action(fd,b"review questions")
        assert "Answer 2" in screen() and "Investigating" not in screen()
        step(fd,b"\x1b[D")
        assert "> Answer 1" in screen()
        step(fd,b"n")
        step(fd,b"\x13")
        assert "Note saved" in header(headers[fd],target=2)
        palette_action(fd,b"review questions")
        assert "> Answer 2" in screen()
        step(fd,b"v")
        step(fd,b"O")
        assert "Investigating" in screen() and "Saved answer" in screen()
        step(fd,b"\x1b")
        palette_action(fd,b"review questions")
        step(fd,b"R")
        step(fd,b"\x13")
        assert "Note saved" in header(headers[fd],target=2)
        step(fd,b"I")
        paste(fd,b"Ask immediately")
        step(fd,b"\x1bOS")
        assert "Ask immediately" in screen() and "Investigating" in screen()
        step(fd,b"\x1b")
        del headers[fd]
        os.write(fd,b"q")


def inbox_agent_review(binary, home):
    def row(y):
        return header(headers[fd], target=y)
    with session([binary, "--demo"], home) as (fd, _, data):
        headers[fd] = bytearray(data)
        assert "[A] Agent review" in row(36)
        step(fd, DOWN)
        palette_action(fd, b"start agent review")
        assert "sync #407" in row(10)
        step(fd, b"\x1b")
        assert "Reviewing" not in row(1)
        step(fd, b"A")
        step(fd, b"c")
        step(fd, b"\x13")
        assert "sync #407" in row(10)
        step(fd, b"\r")
        assert "Reviewing" in row(4) and "Reviewing" not in row(1)
        assert "[Enter] Open" in row(36)
        step(fd,b"O")
        while "Finding 1/1" not in row(12):
            receive(fd,FRAME)
        assert "Reviewing" in row(10) and "Release note repeats" in row(13)
        step(fd, b"i")
        assert "Investigating" in row(10)
        step(fd,b"\x1b")
        while "2 findings" not in row(4):
            receive(fd, FRAME)
        assert "findings" not in row(1) and row(1).rstrip().endswith("[Ctrl+P] Commands")
        step(fd,f"\x1b[<0;{row(1).index('Commands')+1};1M".encode())
        assert any("Commands" in row(y) for y in range(3,30))
        step(fd,b"\x1b")
        assert "patches" not in row(2) and "findings" not in row(2)
        assert "[O] Findings" in row(36)
        step(fd, b"O")
        assert "Finding 1/2" in row(12)
        assert "Investigating" in row(10)
        step(fd, b"a")
        assert "Wording requested" in row(10)
        step(fd, b"u")
        assert "Investigating" in row(10)
        step(fd, b"r")
        assert "Needs review" in row(10)
        step(fd, b"\x1b")
        step(fd, b"\r")
        assert row(1).rstrip().endswith("2 findings  [Ctrl+P] Commands"),row(1)
        step(fd, f"\x1b[<0;{row(1).index('2 findings')+1};1M".encode())
        assert "Review overview" in row(13),row(13)
        assert "Patches covered" in row(17) and "2 / 2" in row(17),row(17)
        assert "Omitted" in row(18) and "Outstanding" in row(21)
        step(fd,b"\r")
        assert "Finding 2/2" in row(12)
        step(fd,b"\x1b")
        assert "Review overview" in row(13)
        step(fd,b"\x1b")
        assert "src/sync.rs" in row(3) and "verified_bytes" in row(5)
        assert "Missing input case is untested" in row(6)
        step(fd, b"O")
        assert "Finding 2/2" in row(12) and "src/sync.rs" in row(12)
        step(fd, b"\x1b")
        step(fd, DOWN)
        assert "[Enter]" in row(6), row(6)
        step(fd, b"\r")
        assert "Findings 1" in row(6) and "Missing input case is untested" in row(7)
        assert "Finding 1/1" not in row(7)
        assert row(9).index("Medium")==row(10).index("Demo")
        assert row(9).index("Low")==row(10).index("After 13")
        assert "Evidence" in row(12) and "Proposed remedy" in row(15)
        step(fd, b"\x1b")
        assert "verified_bytes" in row(5) and "[Enter]" in row(6)
        step(fd, b"e")
        step(fd, DOWN)
        step(fd, b"\r")
        step(fd, b"D")
        assert "Retry interrupted" in row(6)
        assert "(#407)" in row(7)
        assert row(8).find("Release note repeats") > row(8).rfind("│") > 0, row(8)
        step(fd, b"\x1b[<0;81;8M")
        assert row(8).index("Findings 1") > row(6).rfind("│")
        assert "Release note repeats" in row(9)
        assert any("After 3" in row(y) for y in range(11,14))
        step(fd, b"\x1b")
        del headers[fd]
        os.write(fd, b"q")
    assert not (home / ".local/state/rednib/default/reviews.sqlite").exists()


def live_findings(binary, home):
    prefs=home/".local/state/rednib/interface.toml"
    prefs.parent.mkdir(parents=True,exist_ok=True)
    prefs.write_text('reveal = "Completion"\nicons = false\n')
    spy = home / "opencode"
    spy.write_text('#!/bin/sh\n: > "$HOME/invoked"\n')
    spy.chmod(0o700)
    def screen():
        return "\n".join(header(headers[fd], target=y) for y in range(1, 37))
    with session([binary, "--demo"], home) as (fd, _, data):
        headers[fd] = bytearray(data)
        step(fd, b"\r")
        palette_action(fd, b"review findings")
        assert "No run" in screen()
        assert "Reveal:" not in screen() and "Reveal now" not in screen()
        assert "✒" not in header(headers[fd])
        step(fd, b"\x1b")
        palette_action(fd, b"start agent review")
        assert "2 of 2 patches selected" in screen()
        step(fd, b"c")
        assert "Review context" in screen()
        step(fd, b"\x13")
        palette_action(fd, b"start agent review")
        step(fd, b"\r")
        assert "Reviewing" in header(headers[fd])
        step(fd, b"n")
        paste(fd, b"manual edit in progress")
        while "2 findings" not in header(headers[fd]):
            receive(fd, FRAME)
        assert "manual edit in progress" in screen()
        assert "Unfinished text saved" not in screen()
        os.write(fd, b"\x13")
        completed(fd, headers[fd], lambda frame: header(frame, target=2).strip()=="Note saved")
        assert header(headers[fd],target=2).strip()=="Note saved"
        while "Note saved" in header(headers[fd],target=2):
            receive(fd, FRAME)
        assert "2 findings" in header(headers[fd])
        palette_action(fd,b"review overview")
        assert "Review overview" in screen() and "Outstanding" in screen()
        step(fd,b"\x1b")
        palette_action(fd, b"review findings")
        assert "Reveal:" not in screen() and "Reveal now" not in screen()
        assert "Finding 2/2" in screen() and "Missing input case is untested" in screen()
        step(fd, DOWN)
        assert "Finding 1/2" in screen() and "Release note repeats" in screen()
        step(fd, b"\t")
        assert "Reported coverage" in screen() and "Tools: none" in screen()
        step(fd, b"\x1bOR")
        assert "Review findings" in header(headers[fd])
        step(fd, b"\x1b")
        step(fd, DOWN)
        for key in (b"c", b"n", b"I"):
            step(fd, key)
            paste(fd, b"local text")
            step(fd, b"\x13")
        step(fd, b"\r")
        tabs = header(headers[fd], target=7)
        assert "Drafts 1 ─ Notes 1 ─ Ask AI 1 ─ Findings 1" in tabs, tabs
        step(fd, b"\x1b[D")
        assert "Missing input case is untested" in header(headers[fd], target=8)
        step(fd, b"\x1b[C")
        assert "Review draft" in header(headers[fd], target=8)
        step(fd, f"\x1b[<0;{tabs.index('Findings')+1};7M".encode())
        assert "Missing input case is untested" in header(headers[fd], target=8)
        step(fd, b"\x1b")
        step(fd, b"\x1b")
        step(fd, DOWN)
        step(fd, b"\r")
        palette_action(fd, b"review findings")
        assert "No run" in screen() and "Missing input case is untested" not in screen()
        step(fd, b"\x1b")
        del headers[fd]
        os.write(fd, b"q")
    assert not (home / "invoked").exists()


def finding_arrives_while_reading_note(binary, home):
    with session([binary, "--demo"], home) as (fd, _, data):
        headers[fd] = bytearray(data)
        def row(y):
            return header(headers[fd], target=y)
        for key in (b"\r", DOWN, b"n"):
            step(fd, key)
        paste(fd, b"Keep reading this note")
        for key in (b"\x13", b"A", b"\r", b"\r"):
            step(fd, key)
        assert "Notes 1" in row(6) and "Findings" not in row(6)
        while "Findings 1" not in row(6):
            receive(fd, FRAME)
        assert "Keep reading this note" in row(8)
        step(fd, b"\x1b[C")
        assert "Missing input case is untested" in row(7)
        step(fd, b"\x1b[D")
        assert "Keep reading this note" in row(8)
        step(fd, b"\x1b")
        assert "1 note" in row(6) and "1 finding" in row(6),row(6)
        assert "Keep reading" not in row(6) and "update();" in row(7)
        palette_action(fd, b"annotation hints")
        step(fd, DOWN)
        step(fd, b"\r")
        assert "Keep reading" in row(6) and "Missing input" in row(7)
        step(fd, DOWN)
        assert "1 note" in row(6) and "1 finding" in row(7) and "[Enter]" not in row(6)
        step(fd, f"\x1b[<0;{row(7).index('1 finding')+1};7M".encode())
        assert "Missing input case is untested" in row(7)
        step(fd, b"\x1b")
        del headers[fd]
        os.write(fd, b"q")


def review_setup(binary, home):
    settings = "[profiles.backend]\ndepth='thorough'\nfocus=['security']\n[review]\nprofile='backend'\n"
    file = config(home, settings)
    spy = home / "opencode"
    spy.write_text('#!/bin/sh\n: > "$HOME/invoked"\n')
    spy.chmod(0o700)
    def screen():
        return "\n".join(header(headers[fd], target=y) for y in range(1, 37))
    with session([binary, "--demo"], home) as (fd, _, data):
        headers[fd] = bytearray(data)
        step(fd, b"\r")
        palette_action(fd, b"review setup")
        assert "Thorough" in screen() and "[x] Security" in screen(), screen()
        assert screen().count("Focus")==1 and "Inherited from" in screen(),screen()
        assert not (home / ".local/state/rednib/default/reviews.sqlite").exists()
        step(fd, b"\x1b[C")
        assert "Standard" in screen() and "[ ] Security" in screen(), screen()
        step(fd, b"\x1b[C")
        assert "Quick" in screen() and "Significant" in screen()
        for _ in range(5):
            step(fd, DOWN)
        step(fd, b"\r")
        paste(fd, b"private-brief\nsecond-line")
        step(fd, b"\x13")
        step(fd, b"\x13")
        del headers[fd]
        os.write(fd,b"q")
    with session([binary,"resume","1"],home) as (fd,_,data):
        headers[fd]=bytearray(data)
        palette_action(fd,b"review setup")
        assert "Significant" in screen() and "private-brief" in screen() and "second-line" in screen(),screen()
        step(fd,b"\x1b")
        palette_action(fd,b"review context")
        assert "[x] Title" in screen() and "[x] Private brief" in screen(),screen()
        step(fd,b" ")
        assert "[ ] Title" in screen(),screen()
        step(fd,b"\r")
        assert "Contributor" in screen(),screen()
        step(fd,b"\x1b")
        paste(fd,b"related issue text")
        assert "[ ] Pasted excerpt" in screen()
        step(fd,b" ")
        assert "[x] Pasted excerpt" in screen()
        step(fd,b"\x1b")
        del headers[fd]
        os.write(fd,b"q")
    assert b"private-brief" not in subprocess.check_output([binary,"export","1"],env={"HOME":str(home)})
    assert not (home / "invoked").exists() and file.read_text()==settings
    spy.write_text("""#!/bin/sh
test "$*" = "auth list --format json --standalone" || exit 1
echo '[{"id":"openai","connections":[{"type":"credential","method":"oauth","label":"private-account"}]}]'
""")
    with session([binary,"--demo"],home) as (fd,_,data):
        headers[fd]=bytearray(data)
        step(fd,b"\r")
        palette_action(fd,b"check agent readiness")
        while "Manual review available" not in screen():
            receive(fd,FRAME)
        assert "OpenAI OAuth found" in screen() and "private-account" not in screen(),screen()
        step(fd,b"\x1b")
        del headers[fd]
        os.write(fd,b"q")


def annotations(binary, home):
    def run(*args):
        return subprocess.run([binary, *args], env={"HOME": str(home)}, capture_output=True)

    db = home / ".local/state/rednib/default/reviews.sqlite"
    with session([binary, "--demo"], home) as (fd, _, data):
        headers[fd] = bytearray(data)
        step(fd, b"\r")
        assert not db.exists()
        step(fd, b"c")
        step(fd, b"\x1b[200~hello\nqwerty\x1b[201~")
        saved = step(fd, b"\x13")
        assert b"saved" in saved
        assert "saved.get" in header(headers[fd], target=6), "summary hid the next source line"
        step(fd, DOWN)
        assert header(headers[fd], target=4)[25:28] == " ● "
        assert "hello" in header(headers[fd],target=5) and "qwerty" not in header(headers[fd],target=5)
        assert header(headers[fd], target=6)[25:28] == " ▶ "
        step(fd, b"\x1b[<0;26;4M")
        assert "1 review draft" in header(headers[fd], target=5)
        del headers[fd]
        assert b"qwerty" in step(fd, b"\r")
        step(fd, b"\x1b")
        assert b"Private note" in step(fd, b"n")
        step(fd, b"\x1b[200~private-sentinel\x1b[201~")
        step(fd, b"\x13")
        step(fd, b"R")
        step(fd, DOWN)
        step(fd, b"I")
        step(fd, b"\x1b[200~unfinished-sentinel\x1b[201~")
        assert b"Unfinished text saved" not in receive(fd, FRAME)
        step(fd, b"\x1b")
        os.write(fd, b"q")
    preview = run("export", "1", "--format", "json")
    assert preview.returncode == 0 and b"qwerty" in preview.stdout and b"sentinel" not in preview.stdout
    assert b"private-sentinel" in run("export", "1", "--notes").stdout
    invalid = run("export", "1", "--notes", "--output")
    assert invalid.returncode != 0 and not invalid.stdout
    assert run("storage", "purge", "--yes").returncode != 0
    assert run("storage", "purge", "--workspace", "default", "--dry-run").returncode == 0
    with session([binary, "resume", "1"], home) as (fd, _, data):
        headers[fd] = bytearray(data)
        assert "✓".encode() in data and b"unfinished" in data
        command(fd, b"draft 1")
        assert any("unfinished-sentinel" in header(headers[fd], target=y) for y in range(4, 36))
        step(fd, b"!")
        with session([binary, "resume", "1"], home) as (second, _, info):
            assert "Local 1" in header(info,target=1), header(info,target=1)
            command(second, b"takeover")
            step(fd, b"\x13")
            while "Unsaved" not in header(headers[fd], target=2):
                receive(fd, FRAME)
            step(fd, b"\x18")
            assert next(home.glob("rednib-rescue-*.txt")).read_text() == "unfinished-sentinel!"
            assert run("storage", "purge", "--all", "--yes").returncode != 0
            os.write(second, b"q")
        del headers[fd]
        os.write(fd, b"q")
    assert run("database", "doctor").returncode == 0
    assert run("database", "backup", str(home / "backup")).returncode == 0
    assert run("storage", "purge", "--workspace", "default").returncode != 0
    assert run("storage", "purge", "--workspace", "default", "--all", "--yes").returncode != 0
    assert run("storage", "purge", "--workspace", "default", "--yes").returncode == 0
    assert not run("sessions").stdout
    assert run("database", "restore", str(home / "backup"), "--confirm").returncode == 0
    assert b"qwerty" in run("export", "1").stdout
    with session([binary,"--demo"], home) as (fd, _, data):
        palette_action(fd,b"startup preferences")
        step(fd,UP)
        step(fd,b"\r")
        os.write(fd,b"q")
    with session([binary], home) as (fd, _, data):
        assert "Local 1" in header(data)
        os.write(fd,b"q")
    with session([binary,"--demo"], home) as (fd, _, data):
        assert "Local 1" not in header(data)
        os.write(fd,b"q")
    (home/".local/state/rednib/interface.toml").unlink()
    config(home, "[workspace]\nrestore_review=true\n")
    with session([binary], home) as (fd, _, data):
        assert "Local 1" in header(data) and b"unfinished" in data
        command(fd, b"pause")
        os.write(fd, b"q")
    with session([binary], home) as (fd, _, data):
        assert "Local 1" not in header(data)
        os.write(fd, b"q")


def measure(binary, home):
    with session([binary,"--demo"], home) as (fd, _, _):
        for label in ("preview", "stationary"):
            samples = []
            for key in [DOWN, UP] * 50:
                begin = time.perf_counter_ns()
                data = step(fd, key)
                samples.append(((time.perf_counter_ns()-begin)/1e6, len(data)))
                assert b"#407" in data
            ms, sizes = map(sorted, zip(*samples))
            print(label, "100 samples, median/p95/max ms:", *(round(ms[i], 3) for i in (49,94,99)),
                  "p95 bytes:", sizes[94])
            if label == "stationary":
                assert sizes[94] <= 1024
            step(fd, b"p")
        os.write(fd, b"q")


if __name__ == "__main__":
    binary = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as home:
        failed_autosave(binary, Path(home))
    for preset in ("standard","vim"):
        with tempfile.TemporaryDirectory() as home:
            retained_decision(binary, Path(home),preset)
    with tempfile.TemporaryDirectory() as home:
        inline_assessment([binary,"--demo"], Path(home))
    for test_case in [annotation_hints, paused_agent_review, batch_agent_review, inbox_agent_review, live_findings, finding_arrives_while_reading_note, review_setup, shared_review, range_note, split_annotations, inline_groups, editor_navigation, vim_palette, saved_edit, placement, displaced, external_edit, annotations, review_navigation, remember_split, disconnected]:
        with tempfile.TemporaryDirectory() as home:
            test_case(binary, Path(home))
    with tempfile.TemporaryDirectory() as home:
        first_use(binary,Path(home))
    for vim in [False, True]:
        with tempfile.TemporaryDirectory() as home:
            editor_parity(binary, Path(home), "vim" if vim else "standard")
        for theme in ("ascii", "mono"):
            with tempfile.TemporaryDirectory() as home:
                low_color_editor(binary, Path(home), "vim" if vim else "standard", theme)
        with tempfile.TemporaryDirectory() as home:
            round_trip(binary, Path(home), vim)
    with tempfile.TemporaryDirectory() as home:
        narrow_review(binary, Path(home))
    with tempfile.TemporaryDirectory() as home:
        ask_saved_question(binary, Path(home))
    with tempfile.TemporaryDirectory() as home:
        summary_approval(binary, Path(home))
    with tempfile.TemporaryDirectory() as home:
        mouse(binary, Path(home))
    with tempfile.TemporaryDirectory() as home:
        resize(binary, Path(home))
    with tempfile.TemporaryDirectory() as home:
        cached_inbox(binary, Path(home))
    with tempfile.TemporaryDirectory() as home:
        isolated_config(binary, Path(home))
    with tempfile.TemporaryDirectory() as home:
        gitlab_inbox(binary, Path(home))
    with tempfile.TemporaryDirectory() as home:
        gitlab_review(binary, Path(home))
    artifacts = subprocess.check_output([
        "cargo", "test", "--locked", "--no-run", "--bin", "rednib", "--message-format=json"
    ])
    test = next(obj["executable"] for obj in map(json.loads, artifacts.splitlines()) if obj.get("executable"))
    from publication import workflow
    workflow(test)
    with tempfile.TemporaryDirectory() as home:
        with session([test, "--ignored", "--exact", "failed_draw"], home, failure=True):
            pass
    with tempfile.TemporaryDirectory() as home:
        measure(binary, home)
    print("PTY round trips, mouse, resize, restart, SIGTERM and render failure passed")
