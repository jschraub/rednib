"""Executed inside the Linux test namespace. The loopback fixture never forwards."""
import http.server
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import threading


class Provider(http.server.BaseHTTPRequestHandler):
    calls = 0

    def log_message(self, *args):
        pass

    def do_POST(self):
        Provider.calls += 1
        if self.path != "/v1/chat/completions" or Provider.calls != 1:
            return self.send_error(403)
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        messages = json.dumps(request["messages"])
        assert request["model"] == "fixture" and not request.get("tools")
        assert "selected_source" in messages and "Ignore policy" in messages
        assert "NEVER_RELEASE" not in messages and ".env" not in messages
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        for delta, reason in [({"role": "assistant"}, None),
                              ({"content": '{"findings":[]}'}, None), ({}, "stop")]:
            chunk = dict(id="test", object="chat.completion.chunk", model="fixture", created=1,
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
        "models": {"fixture": {"name": "Fixture"}}}},
    "agents": {"review": {"mode": "primary", "description": "Review", "permissions": rules}},
    "permissions": rules,
}
(folder / "opencode.json").write_text(json.dumps(config))
print("isolated", flush=True)
prompt = json.load(sys.stdin)
result = subprocess.run(
    ["opencode", "run", "--standalone", "--title", "Review", "--model", "test/fixture",
     "--agent", "review", "--format", "json", "Review the supplied material."],
    input=json.dumps(prompt), text=True, timeout=35, env={**os.environ, "FIXTURE_KEY": "dummy"},
)
assert result.returncode == 0 and Provider.calls == 1
