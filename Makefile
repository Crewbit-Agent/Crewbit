SHELL := /bin/bash
.DEFAULT_GOAL := help
ROOT := $(abspath .)
RUNTIME := $(ROOT)/.crewbit-local
BACKEND_PID := $(RUNTIME)/backend.pid
FRONTEND_PID := $(RUNTIME)/frontend.pid
BACKEND_LOG := $(RUNTIME)/backend.log
FRONTEND_LOG := $(RUNTIME)/frontend.log
BACKEND_URL := http://127.0.0.1:8080
FRONTEND_URL := http://127.0.0.1:5173

.PHONY: help setup dev dev-backend dev-frontend stop status build test lint
help:
	@printf '%s\n' 'Crewbit local development:' '  make setup          install dependencies and prepare local data' '  make dev            start backend and frontend' '  make dev-backend    start Rust backend' '  make dev-frontend   start Vite frontend' '  make stop           stop only Crewbit-managed processes' '  make status         show PIDs, URLs, and health' '  make build          production frontend and Rust build' '  make test           backend and frontend tests' '  make lint           backend clippy and frontend lint/check'
setup:
	@mkdir -p $(RUNTIME)/data $(RUNTIME)/storage
	@test -f Cargo.toml || (echo 'Run from repository root' >&2; exit 1)
	@command -v cargo >/dev/null || (echo 'cargo is required' >&2; exit 1)
	@command -v npm >/dev/null || (echo 'npm is required' >&2; exit 1)
	@command -v curl >/dev/null || (echo 'curl is required' >&2; exit 1)
	@cd web && npm ci
	@echo 'Setup ready. Local data: $(RUNTIME)/data'
dev: setup
	@$(MAKE) dev-backend
	@$(MAKE) dev-frontend
	@echo 'Frontend: $(FRONTEND_URL) | Backend: $(BACKEND_URL) | Health: $(BACKEND_URL)/healthz'
dev-backend: setup
	@if [ ! -f $(ROOT)/web/dist/index.html ]; then cd web && npm run build; fi
	@if [ -f $(BACKEND_PID) ] && kill -0 $$(cat $(BACKEND_PID)) 2>/dev/null; then echo 'Backend already running (PID '$$(cat $(BACKEND_PID))')'; exit 0; fi
	@if lsof -nP -iTCP:8080 -sTCP:LISTEN >/dev/null 2>&1; then echo 'Port 8080 is in use; set CREWBIT_BIND or stop the owning process.' >&2; exit 1; fi
	@(CREWBIT_BIND=127.0.0.1:8080 CREWBIT_DATA_DIR=$(RUNTIME)/data CREWBIT_DATABASE_PATH=$(RUNTIME)/data/crewbit.sqlite CREWBIT_WEB_DIR=$(ROOT)/web/dist CREWBIT_PUBLIC_ORIGIN=$(BACKEND_URL) CREWBIT_BOOTSTRAP_ENABLED=true cargo run -p crewbit-server --bin crewbit-server >$(BACKEND_LOG) 2>&1 & echo $$! >$(BACKEND_PID))
	@for i in $$(seq 1 60); do curl -fsS $(BACKEND_URL)/healthz >/dev/null 2>&1 && echo 'Backend ready: $(BACKEND_URL)' && exit 0; sleep 1; done; echo 'Backend failed to become ready; see $(BACKEND_LOG)' >&2; $(MAKE) stop; exit 1
dev-frontend: setup
	@if [ -f $(FRONTEND_PID) ] && kill -0 $$(cat $(FRONTEND_PID)) 2>/dev/null; then echo 'Frontend already running (PID '$$(cat $(FRONTEND_PID))')'; exit 0; fi
	@if lsof -nP -iTCP:5173 -sTCP:LISTEN >/dev/null 2>&1; then echo 'Port 5173 is in use; stop the owning process.' >&2; exit 1; fi
	@(cd web && npm run dev -- --host 127.0.0.1 >$(FRONTEND_LOG) 2>&1 & echo $$! >$(FRONTEND_PID))
	@sleep 2; kill -0 $$(cat $(FRONTEND_PID)) 2>/dev/null || (echo 'Frontend failed; see $(FRONTEND_LOG)' >&2; exit 1); echo 'Frontend ready: $(FRONTEND_URL)'
stop:
	@for f in $(BACKEND_PID) $(FRONTEND_PID); do if [ -f $$f ]; then p=$$(cat $$f); kill $$p 2>/dev/null || true; rm -f $$f; fi; done; echo 'Crewbit development processes stopped.'
status:
	@printf 'Backend: '; if [ -f $(BACKEND_PID) ] && kill -0 $$(cat $(BACKEND_PID)) 2>/dev/null; then echo "running PID $$(cat $(BACKEND_PID)) $(BACKEND_URL)"; else echo stopped; fi
	@printf 'Frontend: '; if [ -f $(FRONTEND_PID) ] && kill -0 $$(cat $(FRONTEND_PID)) 2>/dev/null; then echo "running PID $$(cat $(FRONTEND_PID)) $(FRONTEND_URL)"; else echo stopped; fi
	@curl -fsS $(BACKEND_URL)/healthz 2>/dev/null || true
build: setup
	@cd web && npm run build
	@cargo build --release -p crewbit-server

test: setup
	@cargo test --workspace
	@cd web && npm test -- --run
lint: setup
	@cargo fmt --all -- --check
	@cargo clippy --workspace --all-targets -- -D warnings
	@cd web && npm run lint && npm run check
