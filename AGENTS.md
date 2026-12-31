# AGENTS.md

Single source of truth for AI collaboration rules in `us-stock-radar`. If this file conflicts with executable code, trust executable code and update this file accordingly.

## 1. Product Focus & Language Policy

- **Core Focus**: Pure US equity 3-second buy/sell decision and 24/7 monitoring workspace (CLI + VPS server/PWA + Tauri 2 cross-platform client).
- **English-First Open Source**: Default language for code, logs, CLI output, alerts, LLM prompts, UI, and `README.md` is **English**. Keep `README_ZH.md` synchronized when updating major user-facing docs.
- **Subtraction Over Addition**: Focus on high-signal buy/sell discipline, hard risk guardrails, intraday price-level alerts, and outcome tracking. Do not bloat with non-US scrapers or parallel entrypoints.
- **Modern High-Performance Stack**: Rust 2024 (`tokio`, `axum`, `reqwest`, `rusqlite bundled`) + **Bun** + **Vite 8 (Rolldown)** + **TypeScript 7** + **React 19** + **TradingView Lightweight Charts 5** + **Tauri 2**. Prefer latest stable versions; use `bun` exclusively in `apps/mobile` (never mix `npm`/`yarn`).

## 2. Directory Boundaries

- `crates/core/`: Pure Rust engine (UI-agnostic) — US market data & regime, SEC/Finnhub/Yahoo events, deterministic indicators & mechanical trade plans, 3-layer decision funnel & Risk Override.
- `crates/cli/`: Terminal 3-second decision card CLI (`radar check <SYM>`).
- `crates/server/`: 24/7 VPS server — Axum API, SQLite persistence (`watchlist`, `decisions`, `alert_cooldown`, `app_settings`), hot-reload settings, US Eastern scheduler, zero-token intraday price watcher, Telegram/Discord alerts, and static PWA hosting.
- `apps/mobile/`: Tauri 2 + React multi-platform client (Web/PWA, macOS, Windows, Linux, Android, iOS). Keep `apps/mobile/src-tauri` out of root Cargo Workspace members so backend builds do not require GUI/mobile SDKs.
- `deploy/`, `Dockerfile`, `docker-compose.yml`, `.github/workflows/release.yml`, `Makefile`, `scripts/`: Deployment and cross-platform packaging.

## 3. Engineering & Security Guardrails

### 3.1 Decision & Risk Discipline
- **Deterministic Numbers First**: All indicators (EMA/RSI/ATR/VWAP/bias) and trade levels (entry zone, stop-loss, take-profit, R:R) must be computed deterministically in `crates/core/src/indicators.rs`. **Never delegate price arithmetic to the LLM.**
- **Hard Risk Override Supersedes LLM**: Even if the LLM returns `BUY`, hard guardrails (`EARNINGS_LOCK`, overextended bias/RSI, `R:R < threshold`, bearish structure/regime) must downgrade the action in Rust code and record `override_reasons`.
- **Fail-Open Data Sources**: Failure in any secondary data/news/filing source must not crash the main analysis; surface limitations in `data_warnings`.
- **Zero-Token Intraday Watcher**: Frequent intraday polling checks spot price against stored levels only (no LLM calls); all alerts must pass `alert_cooldown`.

### 3.2 Settings & Secret Hygiene
- **Precedence**: `SQLite app_settings (UI saved) > .env / env vars > defaults`, with zero-restart hot reload.
- **No Plaintext Secret Leakage**: `GET /api/settings` returns `value: None` and masked preview (`masked`) for secret keys; `PUT /api/settings` preserves existing secrets on empty input unless explicitly listed in `clear_keys`.
- **Contract Sync**: Any new setting must be added simultaneously to `.env.example`, `crates/server/src/settings.rs`, and `apps/mobile/src/components/SettingsPanel.tsx`.
- **Never Commit Secrets**: `.env`, `*.db`, `*.sqlite` stay ignored; never print raw API keys or tokens in logs or responses.

### 3.3 Git Policy
- Never run `git commit`, `git tag`, or `git push` without explicit user confirmation.

## 4. Verification Matrix

```bash
make test                    # cargo test + apps/mobile bun run build
cargo build -p radar-server  # Ensure server binary matches latest code
make check SYM="NVDA"        # Optional live smoke check for core changes
```
