"""Non-billable LIVE probe of the real runtimes and GitHub session installed on THIS host (no mocks, nothing sent).

Usage: python3 scripts/live_probe.py target/release/crewbit-server   (needs web/dist). Starts a throw-away Crewbit server
with your real PATH and reports what each integration really observed. It never runs a prompt, sends a message or
modifies anything; execution checks are separate owner-confirmed UI actions.
"""
import json, os, subprocess, tempfile, time, urllib.request, sys
BIN=sys.argv[1]; PORT=18322; D=tempfile.mkdtemp(prefix="real-")
env={**os.environ,"CREWBIT_BOOTSTRAP_ENABLED":"true","CREWBIT_PUBLIC_ORIGIN":f"http://127.0.0.1:{PORT}","CREWBIT_BIND":f"127.0.0.1:{PORT}","CREWBIT_WEB_DIR":os.path.abspath("web/dist"),"CREWBIT_DATA_DIR":D,"CREWBIT_DATABASE_PATH":D+"/c.sqlite","CREWBIT_MASTER_KEY_FILE":D+"/m.key",
 }
p=subprocess.Popen([BIN],env=env,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
C=[None]
def call(m,path,body=None,csrf=None):
    r=urllib.request.Request(f"http://127.0.0.1:{PORT}{path}",method=m,data=None if body is None else json.dumps(body).encode(),headers={**({"cookie":C[0]} if C[0] else {}),"content-type":"application/json","origin":f"http://127.0.0.1:{PORT}",**({"x-csrf-token":csrf} if csrf else {})})
    try:
        with urllib.request.urlopen(r,timeout=60) as x:
            sc=x.headers.get_all("set-cookie")
            if sc: C[0]="; ".join(c.split(";")[0] for c in sc)
            return x.status,json.loads(x.read() or b"null")
    except urllib.error.HTTPError as e: return e.code,json.loads(e.read() or b"null")
for _ in range(100):
    try: urllib.request.urlopen(f"http://127.0.0.1:{PORT}/api/v1/auth/status",timeout=.2); break
    except Exception: time.sleep(.05)
call("POST","/api/v1/auth/setup",{"password":"correct horse battery staple 26"})
csrf=call("POST","/api/v1/auth/login",{"password":"correct horse battery staple 26"})[1]["csrf_token"]
for kind in ("codex","claude_code","open_code","github"):
    s,v=call("POST","/api/v1/integrations",{"kind":kind,"config":{}},csrf)
    i=v["id"]; s,v=call("POST",f"/api/v1/integrations/{i}/connect",None,csrf)
    print(kind,{k:v.get(k) for k in("status","observed_version","error_code")},json.dumps({k:v["details"].get(k) for k in("installed","authentication","connectivity","capability","execution_ready","actor","attribution")}))
    if kind=="github" and v.get("status")=="connected":
        # Read-only listing as the owner's own `gh` session; nothing is created or modified.
        sc,r=call("GET",f"/api/v1/integrations/{i}/github/repositories")
        print("github repositories read:",sc,len(r.get("repositories",[])) if sc==200 else r.get("field_errors"))
p.terminate()
