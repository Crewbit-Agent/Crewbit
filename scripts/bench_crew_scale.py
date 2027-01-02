#!/usr/bin/env python3
"""Process-level idle benchmark for N Crew Members (#207 Slice 3c). Standard library only; measurement tooling, not a CI gate.

Starts a release `crewbit-server` on a throwaway data directory with the scheduler ON, creates N Crew Members with a Scheduled
24/7 working period and a Heartbeat, lets it idle, and reports startup latency, RSS, CPU, database size and local API
latency. No Engine, no provider, no integration and no credential exists, so nothing can launch or bill: it measures Crewbit's
own overhead only. Run: python3 scripts/bench_crew_scale.py --binary target/release/crewbit-server --counts 1,10,50,100
"""
import argparse
import json
import os
import socket
import statistics
import subprocess
import tempfile
import threading
import time
import urllib.request
from pathlib import Path

PASSWORD = "bench-only-" + os.urandom(6).hex()


def free_port() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def ps(pid: int) -> tuple[float, float]:
    """(RSS MiB, cumulative CPU seconds) from ps (macOS and Linux)."""
    out = subprocess.run(["ps", "-o", "rss=,cputime=", "-p", str(pid)], capture_output=True, text=True).stdout.split()
    rss = int(out[0]) / 1024
    parts = out[1].replace("-", ":").split(":")
    secs = 0.0
    for p in parts:
        secs = secs * 60 + float(p)
    return rss, secs


class Client:
    def __init__(self, base: str):
        self.base = base
        self.cookies: dict[str, str] = {}  # kept by hand: the session cookie is Secure and a plain-HTTP loopback jar would drop it
        self.csrf = ""

    def call(self, method: str, path: str, body=None):
        data = json.dumps(body).encode() if body is not None else None
        req = urllib.request.Request(self.base + path, data=data, method=method)
        req.add_header("origin", self.base)
        if data is not None:
            req.add_header("content-type", "application/json")
        if self.csrf and method != "GET":
            req.add_header("X-CSRF-Token", self.csrf)
        if self.cookies:
            req.add_header("Cookie", "; ".join(f"{k}={v}" for k, v in self.cookies.items()))
        with urllib.request.urlopen(req, timeout=20) as r:
            for sc in r.headers.get_all("Set-Cookie") or []:
                k, _, v = sc.split(";")[0].partition("=")
                self.cookies[k] = v
            raw = r.read()
            return json.loads(raw) if raw else None


def percentile(xs, p):
    xs = sorted(xs)
    return xs[min(len(xs) - 1, int(len(xs) * p / 100))]


def run(binary: str, n: int, idle_s: int) -> dict:
    port = free_port()
    data = tempfile.mkdtemp(prefix="crewbit-bench-")
    (Path(data) / "bin").mkdir()
    env = {
        "CREWBIT_BOOTSTRAP_ENABLED": "true", "CREWBIT_PUBLIC_ORIGIN": f"http://127.0.0.1:{port}", "CREWBIT_BIND": f"127.0.0.1:{port}",
        "CREWBIT_SCHEDULER": "on", "CREWBIT_DATA_DIR": data, "PATH": str(Path(data) / "bin"),
        "CREWBIT_DATABASE_PATH": str(Path(data) / "crewbit.sqlite"), "CREWBIT_MASTER_KEY_FILE": str(Path(data) / "master.key"),
    }
    t0 = time.perf_counter()
    proc = subprocess.Popen([binary], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    base = f"http://127.0.0.1:{port}"
    try:
        while True:
            try:
                urllib.request.urlopen(base + "/healthz", timeout=1).read()
                break
            except Exception:
                if time.perf_counter() - t0 > 30:
                    raise SystemExit("server did not start")
                time.sleep(0.01)
        startup_ms = (time.perf_counter() - t0) * 1000
        c = Client(base)
        c.call("POST", "/api/v1/auth/setup", {"password": PASSWORD})
        c.csrf = c.call("POST", "/api/v1/auth/login", {"password": PASSWORD})["csrf_token"]
        for k in range(n):
            m = c.call("POST", "/api/v1/crew", {"name": f"Bench {k:03d}", "responsibilities": "Idle benchmark member."})
            c.call("PUT", f"/api/v1/crew-schedule/{m['id']}", {
                "mode": "scheduled", "enabled": True, "time_zone": "UTC", "all_day": True,
                "days": ["mon", "tue", "wed", "thu", "fri", "sat", "sun"], "heartbeat": {"enabled": True, "interval_s": 300}, "row_version": 0})
        time.sleep(5)
        rss0, cpu0 = ps(proc.pid)
        t_idle = time.perf_counter()
        time.sleep(idle_s)
        rss1, cpu1 = ps(proc.pid)
        wall = time.perf_counter() - t_idle
        sched = c.call("GET", "/api/v1/crew-scheduler")
        lat = {}
        for name, path in (("crew list", "/api/v1/crew?limit=100"), ("crew health", "/api/v1/crew-health?limit=100"), ("schedule list", "/api/v1/crew-schedule?limit=100")):
            xs = []
            for _ in range(60):
                t = time.perf_counter()
                c.call("GET", path)
                xs.append((time.perf_counter() - t) * 1000)
            lat[name] = (round(statistics.median(xs), 2), round(percentile(xs, 95), 2))
        # 10 concurrent clients on the heaviest read, steady for the sample
        conc = []
        lock = threading.Lock()

        ready = threading.Barrier(10)

        def worker():
            cl = Client(base)
            cl.csrf = cl.call("POST", "/api/v1/auth/login", {"password": PASSWORD})["csrf_token"]
            ready.wait()
            for _ in range(20):
                t = time.perf_counter()
                cl.call("GET", "/api/v1/crew-health?limit=100")
                with lock:
                    conc.append((time.perf_counter() - t) * 1000)
        ts = [threading.Thread(target=worker) for _ in range(10)]
        [t.start() for t in ts]
        [t.join() for t in ts]
        db = sum(p.stat().st_size for p in Path(data).glob("crewbit.sqlite*"))
        return {
            "crew": n, "startup_ms": round(startup_ms), "rss_mib_after_setup": round(rss0, 1), "rss_mib_after_idle": round(rss1, 1),
            "idle_cpu_percent_of_one_core": round((cpu1 - cpu0) / wall * 100, 3), "idle_seconds": round(wall), "db_bytes": db,
            "api_ms_p50_p95": lat, "crew_health_10_clients_ms_p50_p95": [round(statistics.median(conc), 2), round(percentile(conc, 95), 2)],
            "scheduler_active": bool(sched and sched.get("dispatch", {}).get("active", True)),
        }
    finally:
        proc.terminate()
        try:
            proc.wait(10)
        except subprocess.TimeoutExpired:
            proc.kill()


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--binary", required=True)
    ap.add_argument("--counts", default="1,10,50,100")
    ap.add_argument("--idle-seconds", type=int, default=60)
    a = ap.parse_args()
    size = os.path.getsize(a.binary)
    print(json.dumps({"binary": a.binary, "bytes": size, "host": os.uname().sysname + " " + os.uname().machine}))
    for n in (int(x) for x in a.counts.split(",")):
        print(json.dumps(run(a.binary, n, a.idle_seconds)), flush=True)
