# Developer shortcuts. Everything runs through the Dagger pipeline in ci/, so the
# only host requirement is `dagger` plus a container runtime (docker or podman).
#
#   make dev                       # SpacetimeDB + module + client, then open the printed URL
#   make dev PERSIST=1             # keep game data between runs
#   make dev CLIENT_PORT=18080     # host port already taken? remap it
#   make check                     # type-check the client
#   make test                      # server unit tests (cargo test)
#   make all                       # what CI runs: type-check + tests + build client + build server
#   make bindings                  # regenerate client/src/module_bindings, then review with git diff

DB_PORT     ?= 3000
CLIENT_PORT ?= 8080
CALL        := dagger -m ci call
PERSIST_FLAG := $(if $(PERSIST),--persist,)

.DEFAULT_GOAL := help
.PHONY: help dev check test all build-client build-server bindings

help: ## Show this help
	@grep -E '^[a-z-]+:.*## ' $(MAKEFILE_LIST) | awk -F':.*## ' '{printf "  %-14s %s\n", $$1, $$2}'

dev: ## Start SpacetimeDB + published module + client (Ctrl-C to stop)
	@echo "Client:       http://localhost:$(CLIENT_PORT)/?server=localhost:$(DB_PORT)"
	@echo "SpacetimeDB:  ws://localhost:$(DB_PORT)"
	$(CALL) dev $(PERSIST_FLAG) up --ports $(DB_PORT):3000 --ports $(CLIENT_PORT):8080

check: ## Type-check the client
	$(CALL) check

test: ## Run the server unit tests (cargo test)
	$(CALL) test

all: ## Type-check + server tests + build client + build server
	$(CALL) all

build-client: ## Bundle the client into ./dist
	$(CALL) build-client export --path ./dist

build-server: ## Compile the server module to ./tabletap.wasm
	$(CALL) build-server export --path ./tabletap.wasm

bindings: ## Regenerate TypeScript bindings from the server module
	$(CALL) bindings export --path client/src/module_bindings --wipe
	@echo "Review with: git diff client/src/module_bindings"
