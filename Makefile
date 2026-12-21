SHELL := /bin/bash
.DEFAULT_GOAL := help
ROOT := $(abspath .)
RUNNER := $(ROOT)/scripts/dev_runner.sh
.PHONY: help setup dev dev-hot dev-backend dev-frontend stop status build test lint
help:
	@printf '%s\n' 'Crewbit local development:' '  make setup          verify/install dependencies' '  make dev            start Rust backend with compiled SPA (8080)' '  make dev-hot        start backend plus Vite HMR (explicit)'  '  make dev-backend    start Rust backend' '  make dev-frontend   start Vite frontend' '  make stop           verified graceful shutdown' '  make status         health and process status' '  make build          production build' '  make test           tests' '  make lint           checks'
setup:
	@$(RUNNER) setup
dev: setup
	@$(RUNNER) start backend
dev-hot: setup
	@$(RUNNER) start all
dev-backend: setup
	@$(RUNNER) start backend
dev-frontend: setup
	@$(RUNNER) start frontend
stop:
	@$(RUNNER) stop
status:
	@$(RUNNER) status
build: setup
	@cd web && npm run build
	@cargo build --release -p crewbit-server
test: setup
	@cargo test --workspace
	@cd web && npm test -- --run
lint:
	@cargo fmt --all -- --check
	@cargo clippy --workspace --all-targets -- -D warnings
	@cd web && npm run lint && npm run check
