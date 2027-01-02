import json
import os
import sqlite3
import tempfile
import threading
import time
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
from terminal import drain_until
from terminal import session, command, receive, step, paste, header, DOWN, FRAME, palette_action, completed

base, head = "a" * 40, "b" * 40
date = "2026-01-01T00:00:00Z"
replies = ("partial", "quota", "cancel", "denied")
corrections = ("conflict", "permission", "delete")
pull = dict(id=91, number=9, state="open", title="TestReview", user=dict(login="ren"),
            created_at=date, updated_at=date, draft=False, requested_reviewers=[dict(login="sam")],
            labels=[], assignees=[], head=dict(sha=head, ref="topic"),
            base=dict(sha=base, ref="main", repo=dict(id=1, full_name="org/ui")))


class Host(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, data):
        body = json.dumps(data).encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        path = self.path.split("?")[0]
        if self.server.mode == "agent-stack":
            stack = dict(id=130, number=42, size=2, base=dict(ref="main", sha=base))
            repo = pull["base"]["repo"]
            first = dict(pull, stack=dict(stack, position=1), head=dict(pull["head"], repo=repo))
            second = dict(pull, id=92, number=10, title="SecondReview", stack=dict(stack, position=2),
                          base=first["head"], head=dict(sha="d"*40, ref="next", repo=repo))
            if path.endswith("/stacks/42"):
                return self.reply(dict(id=130, number=42, open=True, base=stack["base"], pull_requests=[first,second]))
            if path.endswith("/pulls"):
                return self.reply([first,second])
            if path.endswith("/pulls/9"):
                return self.reply(first)
            if path.endswith("/pulls/10"):
                return self.reply(second)
        if "/compare/" in path:
            self.server.compares.append(path)
            if self.server.mode == "opening":
                self.server.accepted.set()
                assert self.server.release.wait(5)
            target = path.split("/compare/")[1].split("...")[0]
            if getattr(self.server, "single_origin", False) and target != base:
                return self.reply(dict(base_commit=dict(sha=target), merge_base_commit=dict(sha=target), files=[]))
            self.reply(dict(base_commit=dict(sha=target), merge_base_commit=dict(sha=base),
                            files=[dict(filename="example.rs", status="modified",
                                        patch=getattr(self.server, "patch", "@@ -1 +1 @@\n-old\n+new"))]))
        elif self.server.mode == "stack" and path.endswith("/stacks/42"):
            self.reply(dict(id=130, number=42, open=True, base=dict(ref="main"),
                            pull_requests=[dict(row, head=dict(row["head"], repo=row["base"]["repo"]))
                                           for row in reversed(self.server.stack)]))
        elif self.server.mode == "stack" and "/pulls" in path:
            rows = self.server.stack
            if path.endswith("/pulls"):
                self.reply(rows)
            else:
                self.reply(next((r for r in rows if path.endswith(f"/pulls/{r['number']}")), []))
        elif path.endswith("/pulls"):
            if self.server.mode == "agent-batch":
                self.reply([pull, dict(pull, id=92, number=10, title="SecondReview", head=dict(sha="d"*40, ref="next"))])
            elif self.server.mode == "refresh":
                assert self.server.release.wait(5)
                self.reply([pull, dict(pull, id=92, number=10, title="FreshResult")])
            else:
                self.reply([pull])
        elif path.endswith("/pulls/10") and self.server.mode == "agent-batch":
            self.reply(dict(pull, id=92, number=10, title="SecondReview", head=dict(sha="d"*40, ref="next")))
        elif path.endswith("/pulls/9"):
            if self.server.mode in ("cached", "retarget", "stale"):
                self.server.accepted.set()
                assert self.server.release.wait(5)
                if self.server.mode == "stale":
                    self.send_error(503)
                    return
                if self.server.mode == "retarget":
                    self.reply(dict(pull, base=dict(pull["base"], sha="d"*40, ref="stable")))
                else:
                    self.reply(dict(pull, head=dict(sha="c"*40, ref="topic")))
                return
            moved = (self.server.mode == "push" and self.server.reads) or (
                self.server.mode == "partial" and len(self.server.writes) == 3)
            self.reply(dict(pull, head=dict(sha="c"*40, ref="topic")) if moved else pull)
        elif path == "/user":
            self.server.identities = getattr(self.server, "identities", 0) + 1
            switched = self.server.mode == "switched" and self.server.identities > 1
            self.reply(dict(id=8 if switched else 7, login="sam"))
        else:
            self.reply([])

    def do_POST(self):
        payload = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        query = payload["query"]
        if query.startswith("mutation"):
            self.server.writes.append(payload)
            if self.server.mode == "crash":
                self.server.process.kill()
                return
            if self.server.mode in ("lost","ambiguous","verify"):
                return
            if self.server.mode == "delete":
                return
            if "resolveReviewThread" in query:
                self.send_error(403)
                return
            if "addPullRequestReviewThreadReply" in query:
                if self.server.mode == "cancel":
                    self.server.accepted.set()
                    assert self.server.release.wait(5)
                if self.server.mode == "quota":
                    self.send_error(429)
                    return
                self.reply(dict(data=dict(addPullRequestReviewThreadReply=dict(
                    comment=dict(id=str(len(self.server.writes)), state="SUBMITTED")))))
                return
            data = dict(addPullRequestReview=dict(pullRequestReview=dict(id="result", state="COMMENTED")))
        elif "repository(" in query:
            self.server.reads += 1
            pr = dict(id="pr", fullDatabaseId="91", headRefOid=head, baseRefOid=base,
                      baseRefName="main", state="OPEN", locked=False, author=dict(login="ren"))
            data = dict(repository=dict(viewerPermission="WRITE", isArchived=False, pullRequest=pr))
        else:
            field = next(f for f in ("reviewThreads", "reviews", "comments") if f+"(" in query)
            nodes = []
            if field == "comments" and self.server.mode in corrections:
                changed = self.server.reads >= 3
                nodes.append(dict(id="mine", body="intervening" if changed and self.server.mode == "conflict" else "old",
                    author=dict(login="sam"), authorAssociation="MEMBER", viewerDidAuthor=True,
                    viewerCanUpdate=not (changed and self.server.mode == "permission"), viewerCanDelete=True,
                    url="https://github.com/org/ui/pull/9", createdAt=date, updatedAt=date))
            pending = self.server.mode == "pending" and self.server.reads > 1
            if field == "reviews" and ((self.server.mode in ("lost", "crash","ambiguous","verify") and self.server.writes) or pending):
                nodes.append(dict(id="result", state="PENDING" if pending else "COMMENTED", body="Looks good",
                    author=dict(login="sam"), authorAssociation="MEMBER", viewerDidAuthor=True,
                    viewerCanUpdate=True, viewerCanDelete=False, url="https://github.com/org/ui/pull/9",
                    createdAt=time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()), updatedAt=date,
                    commit=dict(oid=head)))
                if self.server.mode=="ambiguous":
                    nodes.append(dict(nodes[0],id="second"))
            more = field == "reviewThreads" and payload["variables"]["cursor"] is None
            if field == "reviewThreads" and not more:
                self.server.pages += 1
                nodes.append(dict(id="old", path="prior.rs", diffSide="LEFT", originalLine=7,
                    isOutdated=True, isResolved=False, viewerCanReply=False, viewerCanResolve=False,
                    viewerCanUnresolve=False, comments=dict(nodes=[], pageInfo=dict(hasNextPage=False))))
                if self.server.mode in replies or self.server.mode=="conversations":
                    messages = [dict(id="root", state="SUBMITTED", body="Review this",
                        author=dict(login="ren"), authorAssociation="MEMBER", viewerDidAuthor=False,
                        viewerCanUpdate=False, viewerCanDelete=False, url="https://github.com/org/ui/pull/9",
                        createdAt=date, updatedAt=date)]
                    for i, request in enumerate(self.server.writes, 1):
                        messages.append(dict(messages[0], id=str(i), viewerDidAuthor=True,
                                             body=request["variables"]["input"]["body"]))
                    nodes.append(dict(nodes[0], id="active", isOutdated=False, viewerCanReply=True, viewerCanResolve=True,
                                      comments=dict(nodes=messages, pageInfo=dict(hasNextPage=False))))
                    if self.server.mode=="conversations":
                        nodes[-1].update(path="example.rs",line=1)
                        nodes.append(dict(nodes[-1],id="second",comments=dict(nodes=[dict(messages[0],id="other",body="Another question")],pageInfo=dict(hasNextPage=False))))
            data = dict(node={field: dict(nodes=nodes, pageInfo=dict(hasNextPage=more, endCursor="more"))})
        self.reply(dict(data=data))


def workflow(test):
    for width in (80,120):
        pointer_choices(test,width)
    for mode in ("opening", "cached", "retarget", "stale", "switched", "parallel", "success", "lost", "crash", "verify", "ambiguous", "pending", "push", *replies, *corrections):
        scenario(test, mode)
    scenario(test,"conversations")


def pointer_choices(test,width):
    from terminal import headers
    with tempfile.TemporaryDirectory() as home, recording_host("conversations") as host:
        args=[test,"--ignored","--exact","manual_review","--nocapture"]
        with session(args,home,width,port=host.server_port,height=24) as (fd,process,data):
            headers[fd]=bytearray(data)
            def find(label):
                for row in range(1,25):
                    line=header(headers[fd],width,row)
                    if label in line:
                        return (line.index(label)+1,row)
            def click(label):
                pos=find(label)
                assert pos,label
                step(fd,f"\x1b[<0;{pos[0]};{pos[1]}M".encode())
            for label,key in [("TestReview",None),("example.rs",b"\r")]:
                if key: step(fd,key)
                if not find(label): receive(fd,label.encode())
            step(fd,b"c")
            paste(fd,b"Local draft")
            step(fd,b"\x13")
            command(fd,b"submit")
            while not find("[c] Comment only"): receive(fd,FRAME)
            click("[c] Comment only")
            click("[Space] Exclude")
            assert find("[Space] Include")
            step(fd,b" ")
            assert find("[Space] Exclude")
            click("[Esc] Back")
            palette_action(fd,b"choose offline content")
            click("Save offline discussions")
            assert find("Type yes")
            click("[Esc] Cancel")
            command(fd,b"threads")
            while not find("[i] Details"): receive(fd,FRAME)
            click("[i] Details")
            click("[Esc] Back")
            assert find("[i] Details")
            del headers[fd]
            process.terminate()
        assert not host.writes and not Path(home,"requests").exists()


@contextmanager
def recording_host(mode):
    with HTTPServer(("127.0.0.1", 0), Host) as host:
        host.writes = []
        host.compares = []
        host.reads = host.pages = 0
        host.mode = mode
        host.accepted, host.release = threading.Event(), threading.Event()
        # The default half-second shutdown poll adds up across isolated scenarios.
        worker = threading.Thread(target=host.serve_forever, kwargs={"poll_interval": 0.02})
        worker.start()
        try:
            yield host
        finally:
            host.release.set()
            host.shutdown()
            worker.join()


def scenario(test, mode):
    with tempfile.TemporaryDirectory() as home, recording_host(mode) as host:
        args = [test, "--ignored", "--exact", "manual_review", "--nocapture"]
        with session(args, home, port=host.server_port, crash=mode=="crash") as (fd, process, initial):
            host.process = process
            if b"TestReview" not in initial:
                initial += receive(fd, b"TestReview")
            # A styled preview can span multiple PTY reads. Compare complete frames.
            if FRAME not in initial.split(b"TestReview", 1)[1]:
                initial += receive(fd, FRAME)
            if mode == "opening":
                identities = host.identities
                try:
                    loading = step(fd, b"\r")
                    assert host.accepted.wait(3)
                    assert host.identities == identities, (identities, host.identities)
                    while "Loading pinned diff" not in header(initial+loading,target=2):
                        loading += receive(fd, FRAME)
                    assert b"Diff details" not in loading, loading[:400]
                    for row in range(3, 34):
                        assert header(initial,target=row) == header(initial+loading,target=row), row
                    cancelled = step(fd, b"\x1b")
                    assert b"Choose repository" not in cancelled
                finally:
                    host.release.set()
                if b"example.rs" not in step(fd, b"\r"):
                    receive(fd, b"example.rs")
                assert host.identities == identities, host.identities
                os.write(fd, b"q")
                return
            if b"example.rs" not in step(fd, b"\r"):
                receive(fd, b"example.rs")
            if mode in ("cached", "retarget", "stale"):
                if b"TestReview" not in step(fd, b"\x1b"):
                    receive(fd, b"TestReview")
                try:
                    opened = step(fd, b"\r")
                    if b"example.rs" not in opened:
                        opened += receive(fd, b"example.rs")
                    assert len(host.compares) == 1, host.compares
                    assert b"Cached diff" in opened, opened[:400]
                    assert host.accepted.wait(2)
                finally:
                    host.release.set()
                expected_status = {"stale":"unverified", "cached":"Revision changed", "retarget":"Retargeted"}[mode]
                while expected_status not in header(opened, target=2):
                    opened += receive(fd, FRAME)
                assert len(host.compares) == 1
                if mode != "stale":
                    step(fd, b"\x1b")
                    if b"example.rs" not in step(fd, b"\r"):
                        receive(fd, b"example.rs")
                    expected = ("d"*40 + "..." + head) if mode == "retarget" else (base + "..." + "c"*40)
                    assert len(host.compares) == 2 and expected in host.compares[-1], host.compares
                os.write(fd, b"q")
                return
            if mode=="conversations":
                data=command(fd,b"threads")
                if b"Outdated" not in data:
                    data+=receive(fd,b"Outdated")
                assert "outside" in header(data+step(fd,b"\r"),target=2)
                step(fd,DOWN)
                step(fd,b"\x1b[<0;10;6M")
                step(fd,b"\r")
                assert b"Local" in step(fd,b"r")
                paste(fd,b"Check the second case")
                step(fd,b"\x13")
                step(fd,b"\x1b")
                with sqlite3.connect(next(Path(home).rglob("reviews.sqlite"))) as db:
                    item=json.loads(db.execute("select work from reviews").fetchone()[0])["items"][0]
                    assert item["link"]=={"Reply":"second"},item
                assert not host.writes
                process.terminate()
                return
            preview = palette_action(fd, b"submit review") if mode == "success" else command(fd, b"submit")
            if b"Submission" not in preview:
                receive(fd, b"Submission")
            if mode == "success":
                assert host.identities == 1, host.identities
                palette_action(fd, b"edit summary")
                for ch in b"Looks good":
                    step(fd, bytes([ch]))
                step(fd, b"\r")
            else:
                command(fd, b"summary Looks good")
            if mode in replies:
                for i in range(3):
                    command(fd, b"reply 2")
                    paste(fd, f"Reply {i}".encode())
                    step(fd, b"\x13")
                command(fd, b"approve")
                if mode == "denied":
                    if b"F8" not in command(fd, b"reply-resolve 1"):
                        receive(fd, b"F8")
            elif mode in corrections:
                action = b"delete g1" if mode == "delete" else b"revise g1 updated"
                if b"F8" not in command(fd, action):
                    receive(fd, b"F8")
            elif mode == "success":
                palette_action(fd, b"comment only")
            else:
                command(fd, b"comment-only")
            assert not host.writes
            if mode == "parallel":
                with session(args, home, port=host.server_port) as (other, peer, frame):
                    if b"TestReview" not in frame:
                        receive(other,b"TestReview")
                    if b"example.rs" not in step(other,b"\r"):
                        receive(other,b"example.rs")
                    step(other,b"n")
                    paste(other,b"local change since preview")
                    with sqlite3.connect(next(Path(home).rglob("reviews.sqlite"))) as db:
                        completed(other,step(other,b"\x13"),lambda _: any(
                            item["text"]=="local change since preview"
                            for item in json.loads(db.execute("SELECT work FROM reviews").fetchone()[0])["items"]))
                    os.write(fd,b"\x1b[19~")
                    receive(fd,b"expired")
                    assert not host.writes and host.identities==2
                    peer.terminate()
                process.terminate()
                return
            os.write(fd, b"\x1b[19~\x1b[19~")
            if mode == "switched":
                receive(fd, b" changed")
                assert host.identities == 2 and not host.writes
                process.terminate()
                return
            if mode == "cancel":
                drain_until(fd, host.accepted.is_set, "host did not receive the first reply")
                os.write(fd, b"\x1b")
                receive(fd, b"topping")
                host.release.set()
            if mode in ("ambiguous","verify"):
                # The preview also shows [v] for revision details.
                receive(fd,b"Uncertain")
                os.write(fd,b"v")
                receive(fd,b"matches:" if mode=="ambiguous" else b"Reviewed")
                if mode=="ambiguous":
                    command(fd,b"retry 1 --risk-duplicate")
                    step(fd,b"\x1b")
                    command(fd,b"receipts")
                    assert len(host.writes)==1
                    process.terminate()
                    return
                process.terminate()
            elif mode != "crash":
                receive(fd, {"success": b"Reviewed", "lost": b"Uncertain", "delete": b"Uncertain",
                             "cancel": b"Unsent"}.get(mode, b"Failed"))
                process.terminate()
        if mode in ("lost", "crash"):
            with sqlite3.connect(next(Path(home).rglob("reviews.sqlite"))) as db:
                state, work = db.execute("select state,work from reviews").fetchone()
                assert state == "open"
                assert json.loads(work)["records"][0]["outcome"] == ("InFlight" if mode=="crash" else "Uncertain")
            with session(args, home, port=host.server_port) as (fd, _, initial):
                if b"TestReview" not in initial:
                    receive(fd, b"TestReview")
                os.write(fd, b"\r")
                receive(fd, b"Reviewed")
                os.write(fd, b"q")
        if mode == "success":
            host.mode = "refresh"
            with session(args, home, width=72, port=host.server_port) as (fd, process, data):
                try:
                    assert b"TestReview" in data
                    for frame in (data, data + step(fd, DOWN)):
                        status = header(frame, width=72, target=2)
                        assert "Refreshing" in status and "cached" in status, status
                finally:
                    host.release.set()
                updated = frame + receive(fd, b"FreshResult")
                assert "Refreshing" not in header(updated, width=72, target=2)
                process.terminate()
        assert host.pages
        if mode in ("push", "pending", *replies, *corrections):
            count = {"partial": 3, "quota": 1, "cancel": 1, "denied": 1}.get(mode, 0)
            expected = [dict(pullRequestReviewThreadId="active", body=f"Reply {i}") for i in range(count)]
            if mode == "denied":
                expected.append(dict(threadId="active"))
            if mode == "delete":
                expected.append(dict(id="mine", clientMutationId="mine"))
            assert [r["variables"]["input"] for r in host.writes] == expected
            with sqlite3.connect(next(Path(home).rglob("reviews.sqlite"))) as db:
                state, work = db.execute("select state,work from reviews").fetchone()
                assert state == "open" and json.loads(work)["selection"]["summary"] == "Looks good"
                outcomes = [r["outcome"] for r in json.loads(work)["records"]]
                if mode == "denied":
                    assert outcomes == [{"Published": "1"}, {"Failed": "GitHub HTTP 403"}]
                if mode == "cancel":
                    assert outcomes == [{"Published": "1"}] + ["Cancelled"] * 3
                if mode == "partial":
                    assert outcomes[:3] == [{"Published": str(i)} for i in range(1, 4)]
                    assert "Failed" in outcomes[3]
            return
        request, = host.writes
        assert host.identities >= 2, "Publication requires fresh verification"
        assert request["variables"]["input"] == dict(pullRequestId="pr", commitOID=head,
            event="COMMENT", body="Looks good", threads=[])
        with sqlite3.connect(next(Path(home).rglob("reviews.sqlite"))) as db:
            state, work = db.execute("select state,work from reviews").fetchone()
            assert state == "completed"
            assert json.loads(work)["records"][0]["outcome"] == {"Published": "result"}
