.PHONY: help test check server dev web build-server build-web build-desktop build-android build-ios docker-up docker-down docker-logs clean

SYM ?= NVDA

help: ## Show all available commands
	@awk 'BEGIN {FS = ":.*## "} /^[a-zA-Z0-9_-]+:.*## / {printf "  \033[36m%-16s\033[0m %s\n", $$1, $$2}' $(MAKEFILE_LIST)

test: ## Run Rust unit tests + frontend typecheck & build
	cargo test
	cd apps/mobile && bun run build

check: ## Run 3-second US stock decision check (e.g. make check SYM="NVDA AAPL")
	cargo run -q -p radar-cli -- check $(SYM)

server: ## Start VPS / local server (serves mobile PWA on :8080)
	cargo run -p radar-server

web: ## Start frontend dev server only (:1420)
	cd apps/mobile && bun run dev

dev: ## Start backend + frontend together (Ctrl+C stops both)
	./scripts/dev.sh

build-server: ## Build release radar-server and radar CLI binaries
	cargo build --release -p radar-server -p radar-cli

build-web: ## Build production Web / PWA bundle
	cd apps/mobile && bun install && bun run build

build-desktop: ## Build desktop bundle for current OS (.dmg / .msi / .AppImage)
	cd apps/mobile && bun install && bun run build:desktop

build-android: ## Initialize & build Android APK (requires Android SDK/NDK)
	cd apps/mobile && bun install && ([ -d src-tauri/gen/android ] || bun run init:android -- --ci) && bun run build:android -- --apk

build-ios: ## Initialize & build iOS app (requires macOS + Xcode)
	cd apps/mobile && bun install && ([ -d src-tauri/gen/apple ] || bun run init:ios -- --ci) && bun run build:ios

docker-up: ## Build and start Docker Compose stack in background
	docker compose up -d --build

docker-down: ## Stop Docker Compose stack
	docker compose down

docker-logs: ## Tail Docker container logs
	docker compose logs -f

clean: ## Clean build artifacts
	cargo clean
	rm -rf apps/mobile/dist apps/mobile/src-tauri/target
