# US Stock Radar（纯美股 AI 盯盘与 3 秒买卖决策系统）

[English](README.md) | **简体中文**

基于 **Rust**、**Bun**、**Vite 8 (Rolldown)**、**TypeScript 7**、**TradingView Lightweight Charts 5** 与 **Tauri 2** 构建的高性能纯美股盯盘与 3 秒买卖决策系统。

## 性能栈与核心架构

- **后端引擎（`Rust 2024`）**：`tokio` + `axum` + `reqwest 0.13` + `rusqlite 0.44`（bundled SQLite），Release 开启 `LTO + strip`，VPS 常驻内存约 20~50MB。
- **全平台客户端**：**Bun** + **Vite 8** + **TypeScript 7** + **React 19** + **TradingView Lightweight Charts 5** + **Tauri 2**（覆盖 Web/PWA、macOS、Windows、Linux、Android、iOS）。

### 三层买卖决策漏斗

1. **Layer 1 — 大盘环境与事件硬护栏（Rust，0 Token）**：自动拉取 `SPY` / `QQQ` / `^VIX`，接入免费官方 **SEC EDGAR**（`8-K` / `Form 4`）公告与可选 **Finnhub** 财报日历（临近财报触发 `EARNINGS_LOCK`）。
2. **Layer 2 — 确定性技术指标与机械点位（Rust，0 Token）**：计算 EMA20/50/200、RSI(14)、ATR(14)、VWAP20、乖离率、入场带、止损位、目标位与盈亏比（R:R），绝不让 LLM 编造点位。
3. **Layer 3 — 多空对抗 LLM 终审 + 代码层风控覆写（Risk Override）**：可选调用 OpenAI 兼容模型做多空对抗评估；命中硬护栏时由 Rust 代码强制降级，每次分析输出不可变 SHA-256 `run_digest`。

## 快捷脚本命令

在仓库根目录执行 `make help` 查看全部命令：

```bash
make check SYM="NVDA AAPL"   # 命令行 3 秒买卖判断
make dev                     # 一键启动后端 (:8080) + K 线前端 (:1420)
make server                  # 启动 VPS 后端 + 内置移动端 PWA
make test                    # 运行 Rust 单测 + 前端类型与构建检查
make build-server            # 编译 Release 后端与 CLI 单二进制
make build-desktop           # 打包当前系统桌面端 (.dmg / .msi / .AppImage)
make build-android           # 初始化并打包 Android APK
make build-ios               # 初始化并打包 iOS (macOS + Xcode)
make docker-up               # 一键 Docker 启动 24/7 盯盘服务（限制 256MB 内存）
```

## 1. 环境配置

```bash
cp .env.example .env
```

- **零 Key 也可直接运行**（Yahoo Finance 行情/新闻 + SEC EDGAR 公告 + 确定性规则引擎）。
- 所有可选信息源（OpenAI / DeepSeek / OpenRouter / Finnhub / Brave / Alpaca / Telegram / Discord）的官方申请地址均已标注在 [.env.example](.env.example)。
- 启动后可直接通过手机/网页 **Settings** 页在线修改全部配置（存入 SQLite 持久化、密钥脱敏、零重启热生效）。

## 2. VPS 24/7 部署

**方式 A：Docker Compose 一键部署（推荐，内置完整 K 线 PWA）**

```bash
make docker-up
make docker-logs
```

**方式 B：单二进制 + `systemd` 裸机部署**

```bash
make build-web && make build-server
# 将 target/release/radar-server、apps/mobile/dist、.env 与 deploy/radar-server.service 复制到 VPS
```

建议在 `127.0.0.1:8080` 前面配置 [deploy/Caddyfile.example](deploy/Caddyfile.example)（3 行自动 HTTPS）或 **Tailscale**，手机浏览器打开后「添加到主屏幕」即可全屏当原生 App 使用。

## 3. 全平台自动打包

推送 `v*` 标签或在 GitHub Actions 手动触发 [.github/workflows/release.yml](.github/workflows/release.yml)，可自动云端打包：
- Linux x64 后端与 CLI 单二进制
- macOS / Windows / Linux 桌面安装包
- Android APK
