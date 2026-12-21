#!/usr/bin/env bash
set -Eeuo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
PORT=${CREWBIT_TEST_BACKEND_PORT:-18083}
RUNTIME=$(mktemp -d "${TMPDIR:-/tmp}/crewbit-runner.XXXXXX")
cleanup(){ CREWBIT_RUNTIME_DIR="$RUNTIME" CREWBIT_BACKEND_PORT="$PORT" "$ROOT/scripts/dev_runner.sh" stop >/dev/null 2>&1 || true; kill "${UNRELATED:-}" 2>/dev/null || true; rm -rf "$RUNTIME"; }
trap cleanup EXIT
python3 -m http.server 5173 >/dev/null 2>&1 & UNRELATED=$!
CREWBIT_RUNTIME_DIR="$RUNTIME" CREWBIT_BACKEND_PORT="$PORT" "$ROOT/scripts/dev_runner.sh" start backend
curl -fsS "http://127.0.0.1:$PORT/healthz" >/dev/null
! test -f "$RUNTIME/frontend.pid"
kill -0 "$UNRELATED"
CREWBIT_RUNTIME_DIR="$RUNTIME" CREWBIT_BACKEND_PORT="$PORT" "$ROOT/scripts/dev_runner.sh" start backend >/dev/null
CREWBIT_RUNTIME_DIR="$RUNTIME" CREWBIT_BACKEND_PORT="$PORT" "$ROOT/scripts/dev_runner.sh" stop >/dev/null
! lsof -nP -iTCP:"$PORT" -sTCP:LISTEN >/dev/null 2>&1
echo 'runner regression passed: Rust-only default, occupied 5173 tolerated, idempotent restart, verified stop'
