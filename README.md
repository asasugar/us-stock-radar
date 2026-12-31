<div align="center">

# 📡 US Stock Radar

[![GitHub stars](https://img.shields.io/github/stars/asasugar/us-stock-radar?style=social)](https://github.com/asasugar/us-stock-radar/stargazers)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Rust 2024](https://img.shields.io/badge/Rust-2024-orange?logo=rust&logoColor=white)](Cargo.toml)
[![Bun](https://img.shields.io/badge/Bun-1.3+-fbf0df?logo=bun&logoColor=black)](apps/mobile/package.json)
[![Tauri 2](https://img.shields.io/badge/Tauri-2.x-24C8DB?logo=tauri&logoColor=white)](apps/mobile/src-tauri/tauri.conf.json)
[![Docker](https://img.shields.io/badge/Docker-Ready-2496ED?logo=docker&logoColor=white)](Dockerfile)

> ⚡ Ultra-lightweight, Rust-powered **US equity 3-second buy/sell decision & 24/7 monitoring radar** — combining deterministic technical levels, SEC EDGAR & earnings guardrails, Bull/Bear LLM verdict, zero-token intraday price alerts, and an Apple-HIG cross-platform UI.

[**Preview**](#-preview) · [**Features**](#-features) · [**3-Layer Funnel**](#-3-layer-decision-funnel) · [**Quick Start**](#-quick-start) · [**VPS Deployment**](#-vps-247-deployment) · [**Cross-Platform**](#-multi-platform-packaging)

**English** | [简体中文](README_ZH.md)

</div>

---

## 📱 Preview

<p align="center">
  <img src="docs/assets/mobile-demo.gif" alt="US Stock Radar Mobile Preview" width="320" />
  <br />
  <sub>Apple HIG mobile & desktop UI · Auto / Light / Dark theme · EN / 中文 switch · TradingView K-line with Entry / Stop / Target lines</sub>
</p>

## ✨ Features

| Capability | Details |
| :--- | :--- |
| **3-Second Buy/Sell Card** | Clear action (`BUY` / `WAIT_PULLBACK` / `SELL_REDUCE` / `AVOID`), confidence score, mechanical entry zone, stop-loss, take-profit, R:R ratio, and Bull vs Bear bullets |
| **US Market Guardrails** | Automatic `SPY` / `QQQ` / `^VIX` regime check, free official **SEC EDGAR** (`8-K` / `Form 4`) filings, and optional **Finnhub** earnings lock (`EARNINGS_LOCK` within N days) |
| **Zero-Token Intraday Watcher** | Polls spot prices during US trading hours (`08:00–17:30 ET`) with **zero LLM cost** and pushes Telegram / Discord alerts the moment price hits your Entry Zone, Stop-Loss, or Target |
| **Apple HIG Cross-Platform UI** | Built with **Bun + Vite 8 + TypeScript 7 + React 19 + TradingView Lightweight Charts 5 + Tauri 2**. Follows system Light/Dark mode, supports `EN / 中文`, and ships as Web/PWA, macOS, Windows, Linux, Android APK, and iOS |
| **Live Mobile Settings** | Edit LLM keys, data sources, discipline thresholds, scan times, and alert channels right from your phone — persisted in SQLite with **masked secrets** and **zero-restart hot reload** |
| **Dual Storage Modes** | Switch seamlessly in **Settings**: **Local (On-Device)** runs the Rust engine + local SQLite inside the Tauri app with **zero server needed**; **Remote VPS** connects to `radar-server` for 24/7 scans, alerts & multi-device sync |
| **Outcome Tracking** | Evaluates historical `BUY` calls against live prices (`HIT_TARGET` / `HIT_STOP` / `OPEN`) to measure real win rate |
| **Ultra-Low Footprint** | Single Rust release binary (`LTO + strip`), running 24/7 on a **256MB–512MB VPS** (~20–50MB RAM) |

### Tech Stack & Data Sources

| Layer | Stack / Providers |
| :--- | :--- |
| **Core & Server** | Rust 2024, `tokio`, `axum`, `reqwest 0.13` (`rustls`), `rusqlite 0.44` (bundled SQLite) |
| **Frontend & Packaging** | Bun, Vite 8 (Rolldown), TypeScript 7, React 19, TradingView Lightweight Charts 5, Tauri 2 |
| **US Market Data** | Yahoo Finance (zero-key default), Finnhub (free tier news & earnings calendar), Alpaca (optional), Brave Search (optional) |
| **Regulatory Filings** | Official **SEC EDGAR** JSON API (free, no key required — `8-K`, `Form 4`, `10-Q`, `10-K`) |
| **LLM Providers** | Any OpenAI-compatible API (OpenAI, DeepSeek, OpenRouter, Gemini, custom proxy) |
| **Alert Channels** | Telegram Bot, Discord Webhook |

---

## 🧠 3-Layer Decision Funnel

Instead of letting an LLM hallucinate price targets, US Stock Radar separates **deterministic math** from **qualitative judgment**:

```text
Layer 1: US Regime & Event Guardrails (Rust · 0 Token)
  ├─ SPY / QQQ EMA20 & EMA50 trend + ^VIX volatility check
  ├─ SEC EDGAR 7-day 8-K / Form 4 filing detector
  └─ Earnings calendar lock (<= N days to earnings -> EARNINGS_LOCK)
         │
         ▼
Layer 2: Deterministic Technicals & Mechanical Trade Plan (Rust · 0 Token)
  ├─ EMA20 / EMA50 / EMA200, RSI(14), Wilder ATR(14), 20-day VWAP, EMA20 bias
  └─ Exact Entry Zone, Stop-Loss (ATR / swing low), Target, and R:R ratio
         │
         ▼
Layer 3: Adversarial Bull/Bear Verdict + Hard Risk Override
  ├─ Optional OpenAI-compatible LLM reviews pre-computed facts + news + SEC filings
  ├─ Rust Risk Override always downgrades BUY if any hard guardrail fails
  └─ Immutable SHA-256 run_digest attached for reproducible review
```

---

## 🚀 Quick Start

> Works out of the box with **zero API keys** (Yahoo Finance + SEC EDGAR + deterministic rules). Add `OPENAI_API_KEY` and `FINNHUB_API_KEY` for full LLM Bull/Bear review and earnings lock.

### Option 1: CLI (Fastest — 30 Seconds)

```bash
git clone https://github.com/asasugar/us-stock-radar.git && cd us-stock-radar
cp .env.example .env   # Optional: add API keys (all signup links are inside .env.example)

# Run 3-second decision check on any US ticker
make check SYM="NVDA AAPL TSLA"

# Or output structured JSON
cargo run -q -p radar-cli -- check NVDA --json
```

### Option 2: Local Full Stack (Backend + TradingView K-Line UI)

```bash
make dev
```

Open `http://localhost:1420` — edit all `.env` settings, API keys, and alert channels directly in the **Settings** tab (saved to SQLite and hot-reloaded immediately).

### Option 3: VPS 24/7 Deployment

#### Docker Compose (Recommended — bundles full K-line PWA, 256MB RAM limit)

```bash
cp .env.example .env
# Strongly recommended on public VPS: set RADAR_ACCESS_TOKEN in .env (or via Settings)
make docker-up
make docker-logs
```

#### Bare-Metal Single Binary (`systemd`)

```bash
make build-web && make build-server
# Copy target/release/radar-server, apps/mobile/dist, .env, and deploy/radar-server.service to your VPS
```

For HTTPS + Mobile **"Add to Home Screen"** PWA experience, put [deploy/Caddyfile.example](deploy/Caddyfile.example) (3-line auto-HTTPS) or **Tailscale** in front of `127.0.0.1:8080`.

---

## 📦 Multi-Platform Packaging

Run locally via `Makefile` shortcuts (`make help`):

```bash
make build-web       # Production Web / PWA bundle
make build-desktop   # macOS (.dmg) / Windows (.msi) / Linux (.AppImage & .deb)
make build-android   # Android APK (requires Android SDK / NDK)
make build-ios       # iOS app (requires macOS + Xcode)
```

Or push a `v*` tag / trigger [.github/workflows/release.yml](.github/workflows/release.yml) manually on GitHub Actions to build **Linux x64 binaries + macOS / Windows / Linux desktop installers + Android APK** automatically in the cloud.

---

## 🖥️ CLI Output Example

```text
============================================================
  NVDA  |  $136.67 (-2.46%)  |  2026-12-31 05:31:24 EST
------------------------------------------------------------
  Action: ⛔ AVOID  |  Confidence: 91/100  |  Tech Score: 36/100
  Summary: Avoid a new NVDA entry despite price being inside 134.72–138.62; reassess after trend improvement and an engine-confirmed risk/reward pass.
------------------------------------------------------------
  Entry Zone: $134.72 ~ $138.62   Stop: $118.25 (-13.5%)   Target: $156.14 (+14.2%)
  R:R: 1.06:1 (LOW)   EMA20: $140.33 (Bias -2.61%)   EMA50: $158.81   RSI14: 43.8   ATR14: $7.79
------------------------------------------------------------
  Regime: SPY=729.61 (EMA20=727.01, EMA50=734.60) | QQQ=669.63 | VIX=17.68 -> Neutral
  Guardrails: SEC_FILING_ALERT (2 recent 8-K/Form4)
  Engine: gpt-6.1-sol  |  Run Digest: ffd5578e0a4b78da
============================================================
```

---

## ⚠️ Disclaimer & License

- **Not Financial Advice**: This project is for personal research, workflow automation, and educational purposes only. All signals, price zones, and AI verdicts are informational and do not constitute investment advice.
- **License**: Released under the [MIT License](LICENSE).
