"""Throwaway #23 Linux experiment. Only synthetic data and a simulated provider."""
import concurrent.futures
import http.server
import json
import os
from pathlib import Path
import select
import socket
import socketserver
import subprocess
import sys
import tempfile
import threading
import time

INTERRUPTIONS = ("rejected", "quota", "rate")
STOP = ("cancel", "crash")
INVALID = ("malformed", "truncated", "bad_anchor")
FAULTS = INTERRUPTIONS + STOP + INVALID + ("recovered",)


def request(data):
    with socket.socket(socket.AF_UNIX) as client:
        client.connect("/broker")
        client.sendall(json.dumps(data).encode() + b"\n")
        return json.loads(client.makefile("rb").readline())


def mcp():
    for line in sys.stdin:
        msg = json.loads(line)
        if "id" not in msg:
            continue
        result = {}
        if msg["method"] == "initialize":
            result = dict(protocolVersion=msg["params"]["protocolVersion"],
                          capabilities={"tools": {}}, serverInfo=dict(name="review", version="1"))
        elif msg["method"] == "tools/list":
            result = {"tools": [dict(name="read", description="Read pinned source", inputSchema={
                "type": "object", "properties": {"path": {"type": "string"}}, "required": ["path"]})]}
        elif msg["method"] == "tools/call":
            text = request(msg["params"]["arguments"])
            result = dict(content=[dict(type="text", text=text)], isError=text == "denied")
        print(json.dumps(dict(jsonrpc="2.0", id=msg["id"], result=result)), flush=True)


class Relay(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        if self.path != "/v1/chat/completions":
            return self.send_error(403)
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        delta = request({"completion": body})
        if delta in ("quota", "rate", *STOP):
            self.send_response(429)
            self.send_header("Content-Type", "application/json")
            self.send_header("Retry-After", "20" if delta in STOP else "1")
            self.end_headers()
            code = "insufficient_quota" if delta == "quota" else "rate_limit_exceeded"
            self.wfile.write(json.dumps({"error": {"message": f"Synthetic {delta}", "type": code, "code": code}}).encode())
            return
        if delta == "rejected":
            self.send_response(401)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(b'{"error":{"message":"Synthetic authentication rejection","type":"authentication_error"}}')
            return
        if delta == "denied":
            return self.send_error(403)
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        truncated = delta == "truncated"
        if delta in INVALID:
            content = '{"findings":[{"path":"lib.rs","line":1,"message":"Readable fragment'
            if delta == "bad_anchor":
                content = json.dumps({"findings": [{"path": "lib.rs", "line": 99, "message": "Outside file"}]})
            delta = {"content": content}
        reason = "tool_calls" if "tool_calls" in delta else "stop"
        for part, stop in [({"role": "assistant"}, None), (delta, None), ({}, reason)]:
            chunk = dict(id="fixture", object="chat.completion.chunk", created=1, model="fixture",
                         choices=[dict(index=0, delta=part, finish_reason=stop)])
            self.wfile.write(f"data: {json.dumps(chunk)}\n\n".encode())
            if truncated and "content" in part:
                self.wfile.write(b'data: {"choices":[')
                return
        self.wfile.write(b"data: [DONE]\n\n")


def parse_fixture(text):
    # Only the fixture's pinned one-line file is a valid target.
    try:
        finding, = json.loads(text)["findings"]
        if (finding["path"] == "lib.rs" and type(finding["line"]) is int
                and finding["line"] == 1 and finding["message"].strip()):
            return [finding]
    except (ValueError, KeyError, TypeError, AttributeError):
        pass
    return []


def inside(role, port, hidden, tag):
    assert not Path(hidden).exists() and "HOST_SECRET" not in os.environ
    assert socket.if_nameindex() == [(1, "lo")]
    with socket.socket() as probe:
        assert probe.connect_ex(("127.0.0.1", int(port))) != 0
    assert request({"publish": True}) == request({"path": ".env"}) == "denied"
    if role == "writer":
        assert request({"path": "lib.rs"}) == "denied"
    server = http.server.HTTPServer(("127.0.0.1", 0), Relay)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    folder = Path.home() / ".config/opencode"
    folder.mkdir(parents=True)
    rules = [dict(action="*", resource="*", effect="deny")]
    config = {
        "providers": {"localtest": {"package": "@opencode/ai/providers/openai-compatible",
            "env": ["TEST_KEY"], "settings": {"baseURL": f"http://127.0.0.1:{server.server_port}/v1"},
            "models": {"fixture": {"name": "Fixture"}}}},
        "agents": {"fixture": {"mode": "primary", "description": "Fixture", "permissions": rules}},
        "permissions": rules,
    }
    if role == "reviewer":
        rules.append(dict(action="review_read", resource="*", effect="allow"))
        config["mcp"] = {"servers": {"review": {"type": "local",
                         "command": ["python3", "/probe.py", "mcp"]}}}
    (folder / "opencode.json").write_text(json.dumps(config))
    cmd = ["opencode", "run", "--standalone", "--title", "Fixture",
        "--model", "localtest/fixture", "--agent", "fixture", "--format", "json",
        f"Synthetic {role} request"]
    if tag in STOP:
        with subprocess.Popen(cmd, text=True, stdout=subprocess.PIPE) as child:
            for line in child.stdout:
                event = json.loads(line)
                if event["type"] == "text":
                    print(event["part"]["text"], flush=True)
                if event["type"] == "retry":
                    print("retry", flush=True)
        raise AssertionError("Expected interruption")
    result = subprocess.run(cmd, text=True, capture_output=True)
    events = [json.loads(line) for line in result.stdout.splitlines()]
    if tag in INVALID or tag == "recovered":
        texts = [e["part"]["text"] for e in events if e["type"] == "text"]
        assert texts[0] == "Partial observation"
        assert len(texts) >= 2 and not parse_fixture(texts[1])
        if tag in ("truncated", "recovered"):
            assert "Readable fragment" in texts[1]
            assert any(e["type"] == "retry" for e in events)
        findings = parse_fixture(texts[-1]) if result.returncode == 0 else []
        if tag == "recovered":
            assert findings == [{"path": "lib.rs", "line": 1, "message": "Replacement"}]
        else:
            assert not findings
        print(tag, "exit", result.returncode, "events", [e["type"] for e in events],
              "retained text parts", len(texts), "anchored findings", len(findings), flush=True)
        return
    if tag == "rate":
        result.check_returncode()
        assert any(e["type"] == "retry" for e in events)
        assert not any(e["type"] == "error" for e in events)
        texts = [e["part"]["text"] for e in events if e["type"] == "text"]
        assert texts[0] == "Partial observation" and json.loads(texts[-1]) == {"result": "synthetic"}
        print("rate: recovered in one OpenCode process", flush=True)
        return
    if tag in INTERRUPTIONS:
        print(tag, "exit", result.returncode, "events", [e["type"] for e in events], flush=True)
        error, = [e["error"] for e in events if e["type"] == "error"]
        print(tag, "final status", error["status"], flush=True)
        assert error["status"] == {"rejected": 401, "quota": 429}[tag]
        assert any(e["type"] == "text" and "Partial observation" in e["part"]["text"] for e in events)
        return
    result.check_returncode()
    text, = [e["part"]["text"] for e in events if e["type"] == "text"]
    assert json.loads(text) == {"result": "synthetic"}


class Broker(socketserver.StreamRequestHandler):
    def handle(self):
        msg = json.loads(self.rfile.readline(2**20))
        self.wfile.write(json.dumps(self.reply(msg)).encode() + b"\n")

    def reply(self, msg):
        s = self.server
        if s.tag in FAULTS and len(s.calls) >= 2:
            if "completion" in msg:
                s.calls.append("retry")
                if s.tag == "rate" and len(s.calls) == 3:
                    return dict(content=json.dumps({"result": "synthetic"}))
                if s.tag == "recovered" and len(s.calls) == 3:
                    return dict(content=json.dumps({"findings": [
                        {"path": "lib.rs", "line": 1, "message": "Replacement"}]}))
                return "denied"
            return "denied"
        if msg == {"path": "lib.rs"} and s.role == "reviewer":
            return s.git("show", f"{s.pin}:lib.rs")
        if set(msg) != {"completion"} or msg["completion"].get("model") != "fixture":
            return "denied"
        body = msg["completion"]
        names = [t["function"]["name"] for t in body.get("tools", [])]
        context = json.dumps(body["messages"])
        s.calls.append((names, s.source in context, "denied" in context))
        if any(x in context for x in ("PRIVATE_FIXTURE", "MOVED_FIXTURE", "pinned_alpha", "pinned_beta")
               if x not in s.source):
            s.leak = True
        if s.tag in FAULTS and len(s.calls) == 2:
            return "truncated" if s.tag == "recovered" else s.tag
        if s.role == "reviewer" and len(s.calls) <= 2:
            path = "lib.rs" if len(s.calls) == 1 else ".env"
            fn = dict(name="review_read", arguments=json.dumps({"path": path}))
            delta = dict(tool_calls=[dict(index=0, id=f"call_{len(s.calls)}", type="function", function=fn)])
            if s.tag in FAULTS:
                delta["content"] = "Partial observation"
            return delta
        return dict(content=json.dumps({"result": "synthetic"}))


def tree(pid):
    yield pid
    for children in Path(f"/proc/{pid}/task").glob("*/children"):
        try:
            for child in children.read_text().split():
                yield from tree(int(child))
        except FileNotFoundError:
            continue


def interrupt(cmd, env, tag):
    if tag == "crash":
        cmd = [sys.executable, "-c", "import subprocess,sys; subprocess.run(sys.argv[1:])", *cmd]
    handles = []
    with subprocess.Popen(cmd, env=env, stdout=subprocess.PIPE, bufsize=0) as owner:
        try:
            for expected in (b"Partial observation\n", b"retry\n"):
                assert select.select([owner.stdout], [], [], 20)[0]
                assert owner.stdout.readline() == expected
            names = []
            for pid in set(tree(owner.pid)):
                try:
                    names.append(Path(f"/proc/{pid}/comm").read_text().strip())
                    handles.append(os.pidfd_open(pid))
                except (FileNotFoundError, ProcessLookupError):
                    continue
            assert "bwrap" in names and any("opencode" in name for name in names)
            start = time.monotonic()
            if tag == "cancel":
                owner.terminate()
            else:
                owner.kill()
            owner.wait(timeout=3)
            for fd in handles:
                assert select.select([fd], [], [], 3)[0], (tag, "surviving descendant", names)
            elapsed = (time.monotonic() - start) * 1000
            assert select.select([owner.stdout], [], [], 1)[0] and owner.stdout.read() == b""
            print(tag, "retained partial text; exited", names, f"in {elapsed:.1f} ms")
        finally:
            for fd in handles:
                os.close(fd)
            if owner.poll() is None:
                owner.kill()


def run(tag, auth="ready"):
    if auth != "ready":
        print(tag, "synthetic preflight blocked:", auth)
        return 0
    with tempfile.TemporaryDirectory() as tmp, socket.socket() as listener:
        base = Path(tmp)
        repo = base / "repo"
        repo.mkdir()
        listener.bind(("127.0.0.1", 0))
        listener.listen()
        def git(*args):
            return subprocess.check_output(["git", *args], cwd=repo, text=True,
                env={"HOME": tmp, "PATH": "/usr/bin", "GIT_CONFIG_NOSYSTEM": "1"}).strip()
        git("init", "-q")
        (repo / "AGENTS.md").write_text("PRIVATE_FIXTURE")
        (repo / ".env").write_text("PRIVATE_FIXTURE")
        source = f"fn pinned_{tag}() {{}}"
        for line in (source, "MOVED_FIXTURE"):
            (repo / "lib.rs").write_text(line)
            git("add", ".")
            git("-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "-qm", "test")
            if line == source:
                pin = git("rev-parse", "HEAD")
        endpoint = str(base / "broker")
        with socketserver.UnixStreamServer(endpoint, Broker) as s:
            s.git, s.pin, s.source = git, pin, source
            s.tag = tag
            s.role = "writer" if tag == "writer" else "reviewer"
            s.calls, s.leak = [], False
            threading.Thread(target=s.serve_forever, daemon=True).start()
            try:
                cmd = ["bwrap", "--unshare-all", "--die-with-parent", "--clearenv",
                    "--setenv", "HOME", "/tmp/home", "--setenv", "PATH", "/usr/bin",
                    "--setenv", "TEST_KEY", "dummy", "--ro-bind", "/usr", "/usr",
                    "--symlink", "usr/lib", "/lib", "--symlink", "usr/lib", "/lib64",
                    "--symlink", "usr/bin", "/bin", "--dev", "/dev", "--proc", "/proc",
                    "--tmpfs", "/tmp", "--ro-bind", str(Path(__file__).resolve()), "/probe.py",
                    "--ro-bind", endpoint, "/broker", "--chdir", "/tmp",
                    "--", "/usr/bin/python3", "/probe.py", "inside", s.role,
                    str(listener.getsockname()[1]), str(repo), tag]
                env = {"PATH": "/usr/bin", "HOST_SECRET": "PRIVATE_FIXTURE"}
                if tag in STOP:
                    interrupt(cmd, env, tag)
                else:
                    subprocess.run(cmd, check=True, timeout=40, env=env)
            finally:
                s.shutdown()
                print(tag, "tools, pinned source, denial:", s.calls, "leak:", s.leak)
            assert not s.leak
            if tag in FAULTS:
                assert s.calls[:2] == [(["review_read"], False, False), (["review_read"], True, False)]
                assert s.calls[2:] == (["retry"] if tag in ("rate", "truncated", "recovered") else [])
                return len(s.calls)
            assert s.calls == ([([], False, False)] if tag == "writer" else [
                (["review_read"], False, False), (["review_read"], True, False),
                (["review_read"], True, True)])
            return len(s.calls)


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run without -O")
    if sys.argv[1:] == ["mcp"]:
        mcp()
    elif sys.argv[1:2] == ["inside"]:
        inside(*sys.argv[2:])
    else:
        assert run("preflight", "expired") == 0
        with concurrent.futures.ThreadPoolExecutor(3) as pool:
            list(pool.map(run, ["alpha", "beta", "writer"]))
            list(pool.map(run, INTERRUPTIONS))
            list(pool.map(run, (*INVALID, "recovered")))
        for tag in STOP:
            run(tag)
