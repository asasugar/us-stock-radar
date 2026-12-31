.PHONY: help test check server dev web build-server build-web build-desktop build-android build-ios docker-up docker-down docker-logs clean

SYM ?= NVDA

help: ## 显示所有快捷命令
	@awk 'BEGIN {FS = ":.*## "} /^[a-zA-Z0-9_-]+:.*## / {printf "  \033[36m%-16s\033[0m %s\n", $$1, $$2}' $(MAKEFILE_LIST)

test: ## 运行 Rust 全量单测 + 前端类型与构建检查
	cargo test
	cd apps/mobile && bun run build

check: ## 命令行 3 秒美股买卖判断（例: make check SYM="NVDA AAPL"）
	cargo run -q -p radar-cli -- check $(SYM)

server: ## 启动 VPS / 本地后端服务（内置移动端 PWA，默认 :8080）
	cargo run -p radar-server

web: ## 仅启动移动端/K线前端开发服（:1420）
	cd apps/mobile && bun run dev

dev: ## 一键前后端联调（同时启动 radar-server + apps/mobile，Ctrl+C 自动回收）
	./scripts/dev.sh

build-server: ## 编译 Release 后端与 CLI 单二进制
	cargo build --release -p radar-server -p radar-cli

build-web: ## 构建 Web / PWA 静态产物
	cd apps/mobile && bun install && bun run build

build-desktop: ## 打包当前系统桌面端（macOS .dmg / Windows .msi / Linux .AppImage）
	cd apps/mobile && bun install && bun run build:desktop

build-android: ## 初始化并打包 Android APK（需本机 Android SDK/NDK）
	cd apps/mobile && bun install && ([ -d src-tauri/gen/android ] || bun run init:android -- --ci) && bun run build:android -- --apk

build-ios: ## 初始化并打包 iOS（需 macOS + Xcode）
	cd apps/mobile && bun install && ([ -d src-tauri/gen/apple ] || bun run init:ios -- --ci) && bun run build:ios

docker-up: ## VPS 一键 Docker 构建并后台启动（含完整 K 线 PWA）
	docker compose up -d --build

docker-down: ## 停止 Docker 容器
	docker compose down

docker-logs: ## 查看容器实时日志
	docker compose logs -f

clean: ## 清理构建产物
	cargo clean
	rm -rf apps/mobile/dist apps/mobile/src-tauri/target
