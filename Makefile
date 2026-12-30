.PHONY: help sample dev-backend dev-ui client check test image run e2e contract demo clean

IMAGE ?= syncthing-history:latest
# Any tool with Docker's command line, for example: make image CONTAINER_TOOL=podman
export CONTAINER_TOOL ?= $(shell command -v docker >/dev/null 2>&1 && echo docker || echo podman)
export TZ ?= UTC

help: ## Show this list
	@grep -E '^[a-z0-9-]+:.*##' $(MAKEFILE_LIST) | sed 's/:.*## /\t/' | expand -t 16

sample: ## Create a sample folder in ./sample, replacing the last one
	rm -rf sample
	node tests/fixtures/make.mjs sample

dev-backend: ## Run the backend on ./sample (use with dev-ui)
	cd backend && SCAN_DIRS=../sample LISTEN=127.0.0.1:8080 cargo run

dev-ui: ## Run the UI with live reload, using the backend on port 8080
	cd ui && pnpm install && pnpm dev

client: ## Generate the UI's API client from openapi.yaml
	cd ui && pnpm dlx orval@8.57.0

check: client ## Formatting, lints and types
	cd backend && cargo fmt --check && cargo clippy --all-targets -- -D warnings
	cd ui && pnpm check

test: ## Unit and API tests
	cd backend && cargo test
	cd ui && pnpm test

image: ## Build the container image for this machine
	$(CONTAINER_TOOL) build -f Containerfile -t $(IMAGE) .

run: image sample ## Build the image and run it on ./sample
	SYNCTHING_DATA=./sample SYNCTHING_API_KEY= $(CONTAINER_TOOL) compose up syncthing-history

e2e: image ## Browser tests against the image
	cd tests/e2e && pnpm install && pnpm exec playwright install --only-shell chromium && pnpm test

contract: image ## Check against versions made by a real Syncthing
	node tests/contract/run.mjs

demo: image ## Build the demo, which needs no server, into demo/dist
	node demo/record.mjs demo/recording.json
	cd ui && pnpm install && pnpm build --mode demo --outDir ../demo/dist --emptyOutDir

clean: ## Remove build output
	rm -rf backend/target ui/dist demo/dist demo/recording.json
