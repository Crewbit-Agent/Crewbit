#!/usr/bin/env bash
set -Eeuo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd); RUNTIME=${CREWBIT_RUNTIME_DIR:-$ROOT/.crewbit-local}
BP=${CREWBIT_BACKEND_PORT:-8080}; FP=${CREWBIT_FRONTEND_PORT:-5173}; BIND=${CREWBIT_BIND:-127.0.0.1:$BP}; BURL=${CREWBIT_BACKEND_URL:-http://127.0.0.1:$BP}; FURL=http://127.0.0.1:$FP
mkdir -p "$RUNTIME/data" "$RUNTIME/storage"
pidfile(){ echo "$RUNTIME/$1.pid"; }; logfile(){ echo "$RUNTIME/$1.log"; }
alive(){ [[ -s $(pidfile "$1") ]] && kill -0 "$(cat "$(pidfile "$1")")" 2>/dev/null; }
desc(){ local p=$1 c; for c in $(pgrep -P "$p" 2>/dev/null || true); do desc "$c"; done; echo "$p"; }
stop_one(){ local n=$1 p; [[ -f $(pidfile "$n") ]] || return 0; p=$(cat "$(pidfile "$n")"); if ! kill -0 "$p" 2>/dev/null; then rm -f "$(pidfile "$n")"; return; fi; kill -TERM $(desc "$p") 2>/dev/null || true; for _ in {1..30}; do alive "$n" || { rm -f "$(pidfile "$n")"; return; }; sleep .2; done; echo "$n did not stop (PID $p)" >&2; return 1; }
setup(){
  command -v cargo >/dev/null; command -v npm >/dev/null; command -v curl >/dev/null; command -v lsof >/dev/null
  if [[ ! -d "$ROOT/web/node_modules" || "$ROOT/web/node_modules/.package-lock.json" -ot "$ROOT/web/package-lock.json" ]]; then (cd "$ROOT/web" && npm ci); fi
}
frontend_fingerprint(){
  (cd "$ROOT" && find web/src web -maxdepth 1 -type f \( -name '*.json' -o -name '*.ts' -o -name '*.html' \) -print | sort | while IFS= read -r f; do shasum -a 256 "$f"; done; find web/src -type f -print | sort | while IFS= read -r f; do shasum -a 256 "$f"; done) | shasum -a 256 | awk '{print $1}'
}
ensure_frontend_build(){
  local stamp="$ROOT/web/dist/.crewbit-build.sha256" current previous
  current=$(frontend_fingerprint); previous=$(cat "$stamp" 2>/dev/null || true)
  if [[ ! -f "$ROOT/web/dist/index.html" || "$current" != "$previous" ]]; then
    echo 'Building frontend assets for Rust-hosted SPA...'
    (cd "$ROOT/web" && npm run build >/dev/null)
    printf '%s\n' "$current" > "$stamp"
  else echo 'Frontend assets current; skipping build.'; fi
}
start_one(){ local n=$1 port=$2; alive "$n" && { echo "$n already running (PID $(cat "$(pidfile "$n")"))"; return; }; if lsof -nP -iTCP:"$port" -sTCP:LISTEN >/dev/null 2>&1; then echo "Port $port is occupied; inspect with lsof -nP -iTCP:$port -sTCP:LISTEN" >&2; return 1; fi; if [[ $n == backend ]]; then (cd "$ROOT" && CREWBIT_BIND="$BIND" CREWBIT_DATA_DIR="$RUNTIME/data" CREWBIT_DATABASE_PATH="$RUNTIME/data/crewbit.sqlite" CREWBIT_MASTER_KEY_FILE="${CREWBIT_MASTER_KEY_FILE:-$RUNTIME/data/master.key}" CREWBIT_WEB_DIR="$ROOT/web/dist" CREWBIT_PUBLIC_ORIGIN="$BURL" CREWBIT_BOOTSTRAP_ENABLED=true exec cargo run -p crewbit-server --bin crewbit-server) >"$(logfile backend)" 2>&1 & else (cd "$ROOT/web" && CREWBIT_BACKEND_URL="$BURL" CREWBIT_FRONTEND_PORT="$FP" exec npm run dev -- --host 127.0.0.1 --port "$FP") >"$(logfile frontend)" 2>&1 & fi; echo $! >"$(pidfile "$n")"; }
ready(){ local n=$1 u=$2; for _ in {1..60}; do curl -fsS "$u" >/dev/null 2>&1 && echo "$n ready: $u" && return; alive "$n" || { echo "$n exited; see $(logfile "$n")" >&2; return 1; }; sleep 1; done; echo "$n not ready; see $(logfile "$n")" >&2; return 1; }
start(){ [[ ${1:-all} == backend || ${1:-all} == all ]] && ensure_frontend_build; [[ ${1:-all} == backend || ${1:-all} == all ]] && { start_one backend "$BP"; ready backend "$BURL/healthz"; }; [[ ${1:-all} == frontend || ${1:-all} == all ]] && { start_one frontend "$FP"; ready frontend "$FURL/"; }; return 0; }
status(){ for n in backend frontend; do if alive "$n"; then echo "$n: running PID $(cat "$(pidfile "$n")")"; else echo "$n: stopped"; fi; done; curl -fsS "$BURL/healthz" 2>/dev/null || true; }
case ${1:-status} in setup) setup;; start) start "${2:-all}";; stop) stop_one frontend; stop_one backend; echo 'Crewbit development processes stopped.';; status) status;; *) exit 2;; esac
