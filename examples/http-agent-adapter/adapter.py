#!/usr/bin/env python3
"""Reference implementation of the Crewbit HTTP Agent Adapter contract (`crewbit-agent-adapter/1`).

It is NOT part of the Crewbit deployment and Crewbit never requires it. It is a small, real bridge that runs
one of the host's installed agent CLIs (Codex, Claude Code or OpenCode) non-interactively for each run, so a
Crewbit instance (or any other service) can drive that runtime over HTTP. Standard library only.

Contract (all JSON, bearer authentication required on every request):
  GET  /crewbit/v1/capabilities  -> {"protocol": "crewbit-agent-adapter/1", "capabilities": ["dispatch","status","cancel"], "runtime": "codex"}
  POST /crewbit/v1/runs          {"input": "<prompt>"} -> 202 {"run_id": "...", "status": "running"}
  GET  /crewbit/v1/runs/{id}     -> {"run_id","status": running|completed|failed|cancelled, "output": "<text, <=64 KiB>"}
  POST /crewbit/v1/runs/{id}/stop -> {"run_id","status": "cancelled"|...}

Run:
  CREWBIT_ADAPTER_TOKEN=<long random secret> CREWBIT_ADAPTER_RUNTIME=codex python3 adapter.py
Optional: CREWBIT_ADAPTER_BIND (default 127.0.0.1), CREWBIT_ADAPTER_PORT (default 8765),
CREWBIT_ADAPTER_TIMEOUT seconds (default 300). Transport is plain HTTP: keep it on loopback or put a
TLS-terminating reverse proxy in front of it; Crewbit only talks to HTTPS endpoints unless allow_local is set.
Every run executes in a fresh empty temporary directory with a read-only sandbox where the runtime supports it.
"""
import hmac, json, os, shutil, subprocess, sys, tempfile, threading, uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PROTOCOL = "crewbit-agent-adapter/1"
MAX_BODY = 64 * 1024
MAX_OUTPUT = 64 * 1024
MAX_RUNS = 64
TOKEN = os.environ.get("CREWBIT_ADAPTER_TOKEN", "")
RUNTIME = os.environ.get("CREWBIT_ADAPTER_RUNTIME", "codex")
TIMEOUT = int(os.environ.get("CREWBIT_ADAPTER_TIMEOUT", "300"))
COMMANDS = {
    "codex": lambda p, d: ["codex", "exec", "--sandbox", "read-only", "--skip-git-repo-check", "--ephemeral", "-C", d, p],
    "claude": lambda p, d: ["claude", "-p", p, "--output-format", "text", "--no-session-persistence", "--permission-mode", "plan"],
    "opencode": lambda p, d: ["opencode", "run", p],
}
AUTH_MARKERS = ("could not be refreshed", "sign in again", "log in again", "unauthorized (401)", "401 unauthorized",
                "invalid api key", "not logged in", "please run /login", "authentication_error")
RUNS = {}
LOCK = threading.Lock()


def execute(run_id, prompt):
    work = tempfile.mkdtemp(prefix="crewbit-adapter-")
    try:
        proc = subprocess.Popen(COMMANDS[RUNTIME](prompt, work), cwd=work, stdin=subprocess.DEVNULL,
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        with LOCK:
            RUNS[run_id]["proc"] = proc
        try:
            out, err = proc.communicate(timeout=TIMEOUT)
        except subprocess.TimeoutExpired:
            proc.kill(); proc.communicate()
            status, out = "failed", "timeout"
        else:
            with LOCK:
                cancelled = RUNS[run_id]["status"] == "cancelled"
            status = "cancelled" if cancelled else ("completed" if proc.returncode == 0 else "failed")
            if status == "failed" and any(m in (err or "").lower() for m in AUTH_MARKERS):
                out = "runtime_auth_failed"  # the runtime's own sign-in was rejected; stderr itself is never relayed
    except OSError:
        status, out = "failed", "runtime unavailable"
    finally:
        shutil.rmtree(work, ignore_errors=True)
    with LOCK:
        if RUNS[run_id]["status"] != "cancelled":
            RUNS[run_id]["status"] = status
        RUNS[run_id]["output"] = (out or "")[:MAX_OUTPUT]


class Handler(BaseHTTPRequestHandler):
    server_version = "crewbit-adapter/1"

    def log_message(self, *args):  # never log request lines (may carry prompts)
        pass

    def reply(self, code, body):
        data = json.dumps(body).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def authorised(self):
        given = self.headers.get("Authorization", "")
        return hmac.compare_digest(given.encode(), f"Bearer {TOKEN}".encode())

    def view(self, run_id):
        r = RUNS.get(run_id)
        if not r:
            return None
        return {"run_id": run_id, "status": r["status"], "output": r.get("output", "")}

    def do_GET(self):
        if not self.authorised():
            return self.reply(401, {"error": "unauthorised"})
        if self.path == "/crewbit/v1/capabilities":
            return self.reply(200, {"protocol": PROTOCOL, "capabilities": ["dispatch", "status", "cancel"], "runtime": RUNTIME})
        if self.path.startswith("/crewbit/v1/runs/"):
            with LOCK:
                v = self.view(self.path.rsplit("/", 1)[1])
            return self.reply(200, v) if v else self.reply(404, {"error": "not found"})
        self.reply(404, {"error": "not found"})

    def do_POST(self):
        if not self.authorised():
            return self.reply(401, {"error": "unauthorised"})
        if self.path == "/crewbit/v1/runs":
            n = int(self.headers.get("Content-Length", "0") or 0)
            if n <= 0 or n > MAX_BODY:
                return self.reply(413, {"error": "bad size"})
            try:
                prompt = json.loads(self.rfile.read(n))["input"]
            except (ValueError, KeyError, TypeError):
                return self.reply(400, {"error": "invalid body"})
            if not isinstance(prompt, str) or not prompt.strip():
                return self.reply(400, {"error": "invalid input"})
            run_id = uuid.uuid4().hex
            with LOCK:
                active = sum(1 for r in RUNS.values() if r["status"] == "running")
                if active >= 4 or len(RUNS) >= MAX_RUNS:
                    return self.reply(429, {"error": "busy"})
                RUNS[run_id] = {"status": "running"}
            threading.Thread(target=execute, args=(run_id, prompt), daemon=True).start()
            return self.reply(202, {"run_id": run_id, "status": "running"})
        if self.path.startswith("/crewbit/v1/runs/") and self.path.endswith("/stop"):
            run_id = self.path.split("/")[-2]
            with LOCK:
                r = RUNS.get(run_id)
                if r and r["status"] == "running":
                    r["status"] = "cancelled"
                    if r.get("proc"):
                        r["proc"].kill()
                v = self.view(run_id)
            return self.reply(200, v) if v else self.reply(404, {"error": "not found"})
        self.reply(404, {"error": "not found"})


def main():
    if len(TOKEN) < 24:
        sys.exit("CREWBIT_ADAPTER_TOKEN must be set to a secret of at least 24 characters")
    if RUNTIME not in COMMANDS or shutil.which(RUNTIME) is None:
        sys.exit(f"runtime {RUNTIME!r} is not installed or not supported ({', '.join(COMMANDS)})")
    bind = os.environ.get("CREWBIT_ADAPTER_BIND", "127.0.0.1")
    port = int(os.environ.get("CREWBIT_ADAPTER_PORT", "8765"))
    print(f"crewbit adapter ({RUNTIME}) listening on {bind}:{port}", flush=True)
    ThreadingHTTPServer((bind, port), Handler).serve_forever()


if __name__ == "__main__":
    main()
