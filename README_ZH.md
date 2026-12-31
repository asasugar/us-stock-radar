<div align="center">

# 📡 US Stock Radar

[![GitHub stars](https://img.shields.io/github/stars/asasugar/us-stock-radar?style=social)](https://github.com/asasugar/us-stock-radar/stargazers)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Rust 2024](https://img.shields.io/badge/Rust-2024-orange?logo=rust&logoColor=white)](Cargo.toml)
[![Bun](https://img.shields.io/badge/Bun-1.3+-fbf0df?logo=bun&logoColor=black)](apps/mobile/package.json)
[![Tauri 2](https://img.shields.io/badge/Tauri-2.x-24C8DB?logo=tauri&logoColor=white)](apps/mobile/src-tauri/tauri.conf.json)
[![Docker](https://img.shields.io/badge/Docker-Ready-2496ED?logo=docker&logoColor=white)](Dockerfile)

> ⚡ 基于 Rust 的超轻量**纯美股 3 秒买卖决策与 24/7 盯盘雷达** —— 融合确定性技术点位、SEC 公告与财报硬护栏、多空对抗 LLM 终审、零 Token 盘中到价推送与 Apple 风格全平台客户端

[**效果预览**](#-效果预览) · [**核心特性**](#-核心特性) · [**三层决策漏斗**](#-三层决策漏斗) · [**快速开始**](#-快速开始) · [**VPS 部署**](#-vps-247-部署) · [**全平台打包**](#-全平台打包)

[English](README.md) | **简体中文**

</div>

---

## 📱 效果预览

<p align="center">
  <img src="docs/assets/mobile-demo.gif" alt="US Stock Radar 移动端演示" width="320" />
  <br />
  <sub>Apple HIG 移动端与桌面端 · 跟随系统 / 浅色 / 深色主题 · EN / 中文一键切换 · TradingView K 线叠加买卖/止损/目标线</sub>
</p>

## ✨ 核心特性

| 能力 | 覆盖内容 |
| :--- | :--- |
| **3 秒买卖决策卡片** | 明确输出 `BUY` / `WAIT_PULLBACK` / `SELL_REDUCE` / `AVOID`、置信度、机械入场带、止损位、目标位、盈亏比（R:R）与多空对抗依据 |
| **美股专属事件硬护栏** | 自动拉取 `SPY` / `QQQ` / `^VIX` 判大盘环境，接入免费官方 **SEC EDGAR**（`8-K` / `Form 4`）公告与可选 **Finnhub** 财报日历（临近财报自动锁仓禁追高） |
| **盘中零 Token 到价监控** | 美东交易时段（`08:00–17:30 ET`）定时核对现价（**0 LLM 费用**），股价一跌入入场带、跌破止损位或突破目标位立刻推送 Telegram / Discord |
| **Apple HIG 全平台客户端** | **Bun + Vite 8 + TypeScript 7 + React 19 + TradingView Lightweight Charts 5 + Tauri 2**，支持跟随系统/亮暗双主题、中英文切换，覆盖 Web/PWA、macOS、Windows、Linux、Android APK 与 iOS |
| **手机端在线改配与热生效** | 无需 SSH 改 `.env` 或重启容器，直接在手机「设置」页管理全部 Key、交易纪律与推送参数（SQLite 持久化、密钥脱敏、保存即热重载） |
| **双运行模式（VPS / 纯本地）** | 在「设置」一键切换：**本地单机模式**在 Tauri 原生 App 内直接运行 Rust 引擎 + 本机 SQLite（**零服务器**）；**远端 VPS 模式**连接 `radar-server` 开启 24/7 定时扫描、推送与多端同步 |
| **历史胜率回填复盘** | 一键核验历史 `BUY` 信号是否命中目标位或止损位（`HIT_TARGET` / `HIT_STOP` / `OPEN`），直观评估策略真实胜率 |
| **极致低资源常驻** | Rust Release 单二进制（`LTO + strip`），**256MB–512MB 轻量 VPS** 即可 24/7 稳定运行（常驻内存约 20–50MB） |

### 技术栈与数据源

| 层级 | 技术栈 / 数据来源 |
| :--- | :--- |
| **核心引擎与服务端** | Rust 2024、`tokio`、`axum`、`reqwest 0.13` (`rustls`)、`rusqlite 0.44`（bundled SQLite） |
| **跨端前端与打包** | Bun、Vite 8 (Rolldown)、TypeScript 7、React 19、TradingView Lightweight Charts 5、Tauri 2 |
| **美股行情与新闻** | Yahoo Finance（免 Key 默认兜底）、Finnhub（免费层美股新闻与财报日历）、Alpaca（可选）、Brave Search（可选） |
| **监管公告** | 美国证监会 **SEC EDGAR** 官方免费 JSON API（无需 Key，`8-K` / `Form 4` / `10-Q` / `10-K`） |
| **AI 大模型** | 任意 OpenAI 兼容协议（OpenAI、DeepSeek、OpenRouter、Gemini、中转站等） |
| **推送渠道** | Telegram Bot、Discord Webhook |

---

## 🧠 三层决策漏斗

避免让大模型凭空编造买卖点位，系统将**确定性数值计算**与**定性消息面终审**彻底分离：

```text
Layer 1：美股大盘与事件硬护栏（Rust · 0 Token）
  ├─ SPY / QQQ EMA20 & EMA50 趋势 + ^VIX 波动率水位
  ├─ SEC EDGAR 近 7 日 8-K 重大事项 / Form 4 高管买卖检测
  └─ 财报日历护栏（距财报 <= N 天触发 EARNINGS_LOCK）
         │
         ▼
Layer 2：确定性技术指标与机械交易计划（Rust · 0 Token）
  ├─ EMA20 / EMA50 / EMA200、RSI(14)、Wilder ATR(14)、20 日 VWAP、乖离率
  └─ 机械计算入场带、止损位（ATR / 波段低点）、目标位与盈亏比（R:R）
         │
         ▼
Layer 3：多空对抗 LLM 终审 + Rust 硬风控覆写（Risk Override）
  ├─ 可选 OpenAI 兼容模型综合量化事实 + 新闻 + SEC 公告做多空对抗评估
  ├─ 命中硬护栏时由 Rust 代码强制降级，不盲信大模型乐观结论
  └─ 每次分析生成不可变 SHA-256 run_digest 便于事后复盘审计
```

---

## 🚀 快速开始

> **零 API Key 即可直接跑通**（Yahoo Finance 行情/新闻 + SEC EDGAR 公告 + 确定性规则引擎）。填入 `OPENAI_API_KEY` 与 `FINNHUB_API_KEY` 即可激活完整多空对抗终审与财报日历护栏。

### 方式一：命令行 3 秒体验

```bash
git clone https://github.com/asasugar/us-stock-radar.git && cd us-stock-radar
cp .env.example .env   # 可选：.env.example 内已标注所有数据源官方申请地址

# 3 秒查看美股买卖判断
make check SYM="NVDA AAPL TSLA"

# 或输出结构化 JSON
cargo run -q -p radar-cli -- check NVDA --json
```

### 方式二：本地一键联调（后端 + TradingView K 线界面）

```bash
make dev
```

打开 `http://localhost:1420`，可直接进入「设置」页在线填写 API Key、交易纪律参数与推送渠道（存入 SQLite 并立即热生效）。

### 方式三：VPS 24/7 部署

#### Docker Compose（推荐，镜像自带完整 K 线 PWA，限制 256MB 内存）

```bash
cp .env.example .env
# 公网 VPS 部署强烈建议设置 RADAR_ACCESS_TOKEN 访问口令
make docker-up
make docker-logs
```

#### 单二进制 + `systemd` 裸机部署

```bash
make build-web && make build-server
# 将 target/release/radar-server、apps/mobile/dist、.env 与 deploy/radar-server.service 复制到 VPS
```

配合 [deploy/Caddyfile.example](deploy/Caddyfile.example)（3 行自动 HTTPS）或 **Tailscale** 暴露 HTTPS 后，在手机浏览器点**「添加到主屏幕」**即可全屏当原生 App 使用。

---

## 📦 全平台打包

在仓库根目录执行 `make help` 查看全部快捷命令：

```bash
make build-web       # 构建 Web / PWA 静态产物
make build-desktop   # 打包当前系统桌面端（macOS .dmg / Windows .msi / Linux .AppImage & .deb）
make build-android   # 初始化并打包 Android APK（需 Android SDK / NDK）
make build-ios       # 初始化并打包 iOS（需 macOS + Xcode）
```

推送 `v*` 标签或在 GitHub Actions 手动触发 [.github/workflows/release.yml](.github/workflows/release.yml)，可自动云端打包 **Linux x64 后端单二进制 + macOS / Windows / Linux 桌面安装包 + Android APK**。

---

## 🖥️ 命令行输出示例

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

## ⚠️ 免责声明与开源协议

- **非投资建议**：本项目仅用于个人投研辅助、交易纪律自动化与技术学习，所有信号、点位与 AI 评估均不构成任何投资建议。
- **开源协议**：基于 [MIT License](LICENSE) 开源。
