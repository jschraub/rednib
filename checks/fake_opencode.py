"""Local OpenCode surface for Rust tests. Never invokes an installed agent."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import sys
import threading

home = Path.home()
renewal = threading.Barrier(2, timeout=4)
renewed = threading.Event()


class Service(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, data, code=200):
        body = json.dumps(data).encode()
        self.send_response(code)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def mode(self):
        assert self.headers["Authorization"] == "Basic b3BlbmNvZGU6Zml4dHVyZQ=="
        return (home/"mode").read_text().strip()

    def do_GET(self):
        mode = self.mode()
        if self.path == "/api/info":
            return self.reply(dict(pid=0 if mode == "restart" else os.getpid(), version="2.6.7"))
        assert self.path.startswith("/api/model?")
        m = dict(providerID="openai", id="fixture", enabled=True, status="active",
                 settings=dict(baseURL="https://chatgpt.com/backend-api/codex"))
        self.reply(dict(data=[m, m] if mode == "duplicate" else [m]))

    def do_POST(self):
        mode = self.mode()
        assert self.path == "/api/experimental/generate/text"
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        assert set(body) == {"model", "prompt"}
        assert body["model"] == {"providerID":"openai","id":"fixture"}
        prompt = body["prompt"]
        assert "UNSELECTED" not in prompt
        with (home/"requests").open("a") as out:
            print(json.dumps(prompt),file=out)
        if mode == "renew":
            # Both requests enter OpenCode before its shared renewal completes.
            if renewal.wait() == 0:
                (home/"renewal").touch(exist_ok=False)
                renewed.set()
            assert renewed.wait(4)
        if mode == "backoff":
            self.connection.settimeout(5)
            assert self.connection.recv(1) == b""
            (home/"disconnected").touch()
            return
        if mode.isdigit():
            return self.reply({"error":"UNSELECTED"},int(mode))
        if mode=="large":
            return self.reply({"data":{"text":"x"*1100000}})
        text = "Use a checked lookup."
        if prompt.startswith("Suggest one review preference"):
            data = json.loads(prompt.split("No tools.\n")[1])
            selected = ([["Private note", "Inspect malformed records"]] if mode == "skill-flow" else
                        [["Saved instruction", "Check bounds"], ["Private note", "Check indexing on empty input"]])
            assert data == {"guidance": [], "input": selected}
            text = json.dumps({"wording":"Check bounds before indexing.", "reason":"Bounds feedback."})
        if prompt.startswith("Review the supplied"):
            data = json.loads(prompt.split("No tools.\n")[1])["input"]
            path = next(p for p in data["paths"] if p.endswith(".rs"))
            line = 13 if path == "src/editor.rs" else 1
            finding = dict(path=path,side="After",first=line,last=line,severity="high",
                confidence="high",category="Correctness",message="Possible panic",
                evidence="Indexing can panic",remedy="Check bounds",limitations=[])
            text = json.dumps(dict(findings=[finding,{}] if mode=="partial" else [finding],
                                   covered=[path]))
        self.reply(dict(data=dict(text=" " if mode=="empty" else text)))


with ThreadingHTTPServer(("127.0.0.1",0),Service) as service:
    state = home/".local/state/opencode"
    state.mkdir(parents=True)
    file = state/"service.json"
    file.write_text(json.dumps(dict(url=f"http://0.0.0.0:{service.server_port}",pid=os.getpid(),
                                    password="fixture",version="2.6.7")))
    file.chmod(0o600)
    cli = home/"opencode"
    cli.write_text("""#!/bin/sh
test "$*" = 'auth list --format json' || exit 1
read -r mode < "$HOME/mode"
if [ "$mode" = signin ]; then
    echo $$ > "$HOME/probing"
    exec /bin/sleep 15
fi
if [ "$mode" = expired ]; then exit 1; fi
echo '[{"id":"openai","connections":[{"type":"credential","method":"oauth"}]}]'
""")
    cli.chmod(0o700)
    threading.Thread(target=service.serve_forever,daemon=True).start()
    print("ready",flush=True)
    sys.stdin.read()
    service.shutdown()
