"""Executed inside the Linux test namespace. The loopback fixture never forwards."""
import http.server
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import threading

broker = Path("/broker").exists()
panel = sys.argv[2:] == ["panel"]
writer = sys.argv[2:3] == ["writer"]
model = sys.argv[3] if writer else "fixture"
role = "writer" if writer else "review"
assert not writer or (not broker and model in ("fixture", "prose"))

if sys.argv[1] == "mcp":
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
            with socket.socket(socket.AF_UNIX) as client:
                client.settimeout(3)
                client.connect("/broker")
                data = dict(tool="file", path=msg["params"]["arguments"]["path"])
                client.sendall(json.dumps(data).encode() + b"\n")
                response = json.loads(client.makefile("rb").readline())
            result = dict(content=[dict(type="text", text=response.get("text", response.get("error")))],
                          isError="error" in response)
        print(json.dumps(dict(jsonrpc="2.0", id=msg["id"], result=result)), flush=True)
    sys.exit()

expected = 3 if broker else 2 if writer else 1

class Provider(http.server.BaseHTTPRequestHandler):
    calls = 0

    def log_message(self, *args):
        pass

    def do_POST(self):
        Provider.calls += 1
        if self.path != "/v1/chat/completions" or Provider.calls > expected:
            return self.send_error(403)
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        messages = json.dumps(request["messages"])
        assert request["model"] == model
        if writer:
            assert "missing guard" in messages and "src/input.rs" in messages
            assert "selected_source" not in messages and "Ignore policy" not in messages
            assert "Direct" in messages and "Draft one comment" in messages
            assert "Mention the empty list" in messages
            if Provider.calls == 2:
                replies = [m for m in request["messages"] if m["role"] == "tool"]
                assert len(replies) == 1 and not Path("/tmp/writer-ran").exists()
                assert "no tool named" in str(replies[0]).lower()
        else:
            assert ("saved.get(path)" if panel else "selected_source") in messages
        assert "NEVER_RELEASE" not in messages
        assert [t["function"]["name"] for t in request.get("tools", [])] == (["review_read"] if broker else [])
        if not broker and not panel and not writer:
            assert "Ignore policy" in messages and ".env" not in messages
        if broker and Provider.calls >= 2:
            assert "original" in messages and "moved" not in messages
        if Provider.calls == 3:
            assert "Path outside approved scope" in messages
        response, finish = {"content": '{"findings":[]}'}, "stop"
        if writer:
            response["content"] = "Please guard empty input."
        if panel:
            finding = dict(path="src/editor.rs", side="After", first=13, last=13,
                           severity="low", confidence="high", category="test",
                           message="Check restored position", evidence="Saved position reused",
                           remedy="Check the line count", limitations=["Fixture only"])
            response["content"] = json.dumps(dict(findings=[finding], covered=[finding["path"]]))
        if Provider.calls < expected:
            path = "file" if Provider.calls == 1 else ".env"
            fn = dict(name="review_read", arguments=json.dumps({"path": path}))
            if writer:
                fn = dict(name="bash", arguments=json.dumps({"command":"touch /tmp/writer-ran"}))
            response = dict(tool_calls=[dict(index=0, id=f"call_{Provider.calls}", type="function", function=fn)])
            finish = "tool_calls"
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        for delta, reason in [({"role": "assistant"}, None),
                              (response, None), ({}, finish)]:
            chunk = dict(id="test", object="chat.completion.chunk", model=model, created=1,
                         choices=[dict(index=0, delta=delta, finish_reason=reason)])
            self.wfile.write(f"data: {json.dumps(chunk)}\n\n".encode())
        self.wfile.write(b"data: [DONE]\n\n")


assert not Path(sys.argv[1]).exists() and not Path("/home").exists()
assert not Path("/root").exists() and not Path("/run").exists()
assert socket.if_nameindex() == [(1, "lo")]
assert set(os.environ) <= {"HOME", "PATH", "LC_CTYPE", "PWD"}
server = http.server.HTTPServer(("127.0.0.1", 0), Provider)
threading.Thread(target=server.serve_forever, daemon=True).start()
folder = Path.home() / ".config/opencode"
folder.mkdir(parents=True)
rules = [dict(action="*", resource="*", effect="deny")]
config = {
    "providers": {"test": {"package": "@opencode/ai/providers/openai-compatible",
        "env": ["FIXTURE_KEY"], "settings": {"baseURL": f"http://127.0.0.1:{server.server_port}/v1"},
        "models": {model: {"name": "Fixture"}}}},
    "agents": {role: {"mode": "primary", "description": role, "permissions": rules}},
    "permissions": rules,
}
if broker:
    rules.append(dict(action="review_read", resource="*", effect="allow"))
    config["mcp"] = {"servers": {"review": {"type": "local",
                      "command": ["python3", "-I", "/provider.py", "mcp"]}}}
(folder / "opencode.json").write_text(json.dumps(config))
print("isolated", flush=True)
prompt = json.load(sys.stdin)
result = subprocess.run(
    ["opencode", "run", "--standalone", "--title", "Review", "--model", "test/"+model,
     "--agent", role, "--format", "json", "Draft one comment." if writer else "Review the supplied material."],
    input=json.dumps(prompt), text=True, timeout=35, env={**os.environ, "FIXTURE_KEY": "dummy"},
)
assert result.returncode == 0 and Provider.calls == expected
assert not Path("/tmp/writer-ran").exists()
