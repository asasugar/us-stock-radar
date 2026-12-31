#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT_DIR"

cleanup() {
  if [[ -n "${SERVER_PID:-}" ]] && kill -0 "$SERVER_PID" 2>/dev/null; then
    kill "$SERVER_PID" 2>/dev/null || true
  fi
}
trap cleanup EXIT INT TERM

echo "[dev] Starting radar-server on http://127.0.0.1:${RADAR_SERVER_PORT:-8080} ..."
cargo run -p radar-server &
SERVER_PID=$!

echo "[dev] Starting apps/mobile (Bun + Vite 8) on http://localhost:1420 ..."
cd "$ROOT_DIR/apps/mobile"
bun install --frozen-lockfile >/dev/null 2>&1 || bun install
bun run dev
