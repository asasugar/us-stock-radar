# US Stock Radar

**English** | [简体中文](README_ZH.md)

High-performance US equity monitoring and 3-second buy/sell decision workspace powered by **Rust**, **Bun**, **Vite 8 (Rolldown)**, **TypeScript 7**, **TradingView Lightweight Charts 5**, and **Tauri 2**.

## Architecture & Tech Stack

- **Core & Server (`Rust 2024`)**: `tokio`, `axum`, `reqwest 0.13`, `rusqlite 0.44` (bundled SQLite). Release builds use `LTO + strip` (~20–50 MB RAM footprint on a VPS).
- **Cross-Platform Client**: **Bun** + **Vite 8** + **TypeScript 7** + **React 19** + **TradingView Lightweight Charts 5** + **Tauri 2** (Web/PWA, macOS, Windows, Linux, Android, iOS).

### 3-Layer Decision Funnel

1. **Layer 1 — Market Regime & Event Guardrails (Rust, 0 Token)**: Checks `SPY` / `QQQ` / `^VIX`, free official **SEC EDGAR** (`8-K` / `Form 4`) filings, and optional **Finnhub** earnings calendar (`EARNINGS_LOCK` within N days).
2. **Layer 2 — Deterministic Technicals & Mechanical Trade Plan (Rust, 0 Token)**: Computes EMA20/50/200, RSI(14), Wilder ATR(14), 20-day VWAP, EMA20 bias, entry zone, stop-loss, take-profit, and R:R ratio. Exact price levels are never delegated to the LLM.
3. **Layer 3 — Adversarial Bull/Bear LLM Verdict + Hard Risk Override**: Optional OpenAI-compatible JSON review; hard discipline guardrails in Rust always override optimistic LLM `BUY` signals. Every run emits an immutable SHA-256 `run_digest`.

## Quick Commands

Run `make help` in the repository root to list all shortcuts:

```bash
make check SYM="NVDA AAPL"   # 3-second CLI buy/sell decision card
make dev                     # Start backend (:8080) + K-line frontend (:1420)
make server                  # Start VPS backend + built-in mobile PWA
make test                    # Run Rust unit tests + frontend typecheck & build
make build-server            # Build release single binaries (radar-server + radar)
make build-desktop           # Bundle desktop app (.dmg / .msi / .AppImage)
make build-android           # Initialize & build Android APK
make build-ios               # Initialize & build iOS app (macOS + Xcode)
make docker-up               # Build & run 24/7 Docker stack (256MB memory limit)
```

## 1. Environment Configuration

```bash
cp .env.example .env
```

- Runs out of the box with **zero API keys** (Yahoo Finance bars/news + SEC EDGAR + deterministic rules).
- Official signup URLs for optional providers (OpenAI / DeepSeek / OpenRouter / Finnhub / Brave / Alpaca / Telegram / Discord) are documented directly in [.env.example](.env.example).
- All settings can also be edited live from the mobile/web **Settings** tab (persisted in SQLite `app_settings` with hot reload and masked secrets).

## 2. VPS 24/7 Deployment

**Docker Compose (Recommended — bundles full TradingView K-line PWA)**

```bash
make docker-up
make docker-logs
```

**Bare-Metal Single Binary (`systemd`)**

```bash
make build-web && make build-server
# Copy target/release/radar-server, apps/mobile/dist, .env, and deploy/radar-server.service to your VPS
```

For HTTPS + Mobile PWA ("Add to Home Screen"), place [deploy/Caddyfile.example](deploy/Caddyfile.example) or **Tailscale** in front of `127.0.0.1:8080`.

## 3. Multi-Platform Client Packaging

Pushing a `v*` tag or manually triggering [.github/workflows/release.yml](.github/workflows/release.yml) builds:
- Linux x64 server & CLI binaries
- macOS, Windows, and Linux desktop installers
- Android APK
