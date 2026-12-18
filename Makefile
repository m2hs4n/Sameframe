# Sameframe — developer shortcuts. Run `make help` for the list.
# Needs GNU make and a POSIX shell; the targets call cargo, npm and docker.

SHELL := /bin/sh
.DEFAULT_GOAL := help

# Development settings (override on the command line: make dev DEV_PORT=9000).
DEV_DATA_DIR       ?= $(CURDIR)/data
DEV_PORT           ?= 8080
DEV_ADMIN_PASSWORD ?= sameframe-dev
IMAGE              ?= sameframe:local
COMPOSE            ?= docker compose

DEV_ENV = SAMEFRAME_DATA_DIR="$(DEV_DATA_DIR)" \
          SAMEFRAME_BIND="127.0.0.1:$(DEV_PORT)" \
          SAMEFRAME_ADMIN_PASSWORD="$(DEV_ADMIN_PASSWORD)" \
          SAMEFRAME_STATIC_DIR="$(CURDIR)/web/build" \
          SAMEFRAME_LOG="$${SAMEFRAME_LOG:-info,sameframe_server=debug}"

.PHONY: help dev server web deps test test-server test-web lint lint-server lint-web \
        fmt build build-web build-server docker up down logs clean

help: ## Show this help
	@echo "Usage: make <target>"
	@echo
	@grep -E '^[a-zA-Z_-]+:.*## ' $(MAKEFILE_LIST) | \
	  awk 'BEGIN {FS = ":.*## "}; {printf "  \033[36m%-14s\033[0m %s\n", $$1, $$2}'
	@echo
	@echo "Dev sign-in: admin / $(DEV_ADMIN_PASSWORD) (first run only), at http://localhost:5173"

web/node_modules: web/package.json web/package-lock.json
	cd web && npm ci --no-audit --no-fund
	@touch web/node_modules

deps: web/node_modules ## Install web dependencies (npm ci)

dev: web/node_modules ## Run server (:8080) and web dev server (:5173) together; Ctrl-C stops both
	@trap 'trap - INT TERM EXIT; kill 0 2>/dev/null' INT TERM EXIT; \
	( cd server && $(DEV_ENV) cargo run ) & \
	( cd web && SAMEFRAME_API="http://127.0.0.1:$(DEV_PORT)" npm run dev ) & \
	wait

server: ## Run only the server (debug build) on :8080
	cd server && $(DEV_ENV) cargo run

web: web/node_modules ## Run only the web dev server on :5173 (proxies /api to :8080)
	cd web && SAMEFRAME_API="http://127.0.0.1:$(DEV_PORT)" npm run dev

test: test-server test-web ## Run all tests

test-server: ## Run server tests (media tests need ffmpeg on PATH)
	cd server && cargo test --locked

test-web: web/node_modules ## Run web unit tests
	cd web && npm test

lint: lint-server lint-web ## Check formatting, clippy, eslint, prettier and svelte-check

lint-server:
	cd server && cargo fmt --check
	cd server && cargo clippy --locked --all-targets -- -D warnings

lint-web: web/node_modules
	cd web && npm run lint
	cd web && npm run check

fmt: web/node_modules ## Format server and web code
	cd server && cargo fmt
	cd web && npm run format

build: build-web build-server ## Release build: web/build and server/target/release/sameframe-server

build-web: web/node_modules
	cd web && npm run build

build-server:
	cd server && cargo build --release --locked

docker: ## Build the Docker image (IMAGE=sameframe:local)
	docker build -t $(IMAGE) .

up: ## docker compose up -d (builds if needed)
	$(COMPOSE) up -d --build
	@echo "Sameframe is starting on http://localhost:$${SAMEFRAME_PORT:-8080}"
	@echo "First admin password: $(COMPOSE) logs sameframe | grep -A3 'first admin'"

down: ## docker compose down (keeps the data volume)
	$(COMPOSE) down

logs: ## Follow the compose logs
	$(COMPOSE) logs -f

clean: ## Remove build output (keeps ./data)
	rm -rf web/build web/.svelte-kit
	cd server && cargo clean
