"""Local scripted responses for the Pinta rehearsal. No inference or API key."""
import json
import subprocess
import sys
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer


class Replay(BaseHTTPRequestHandler):
    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        first = not any(m["role"] == "assistant" for m in request["messages"])
        calls = [
            ("press_key", {"combo": "Ctrl+Shift+g"}),
            ("press_key", {"combo": "Ctrl+s"}),
        ] if first else [("done", {"summary": "Scripted rehearsal complete"})]
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        for i, (name, args) in enumerate(calls):
            call = {
                "index": i, "id": f"call_{len(request['messages'])}_{i}",
                "type": "function",
                "function": {"name": name, "arguments": json.dumps(args)},
            }
            self.event({"tool_calls": [call]})
        self.event({}, "tool_calls")
        self.wfile.write(b"data: [DONE]\n\n")

    def event(self, delta, reason=None):
        choice = {"index": 0, "delta": delta, "finish_reason": reason}
        self.wfile.write(b"data: " + json.dumps({"choices": [choice]}).encode() + b"\n\n")


if __name__ == "__main__":
    with HTTPServer(("127.0.0.1", 0), Replay) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        url = f"http://127.0.0.1:{server.server_port}/v1"
        result = subprocess.run([
            "./target/release/freefall", "run", *sys.argv[1:],
            "--provider", "openai-compat", "--model", "scripted", "--base-url", url,
        ])
        sys.exit(result.returncode)
