# us-stock-radar

纯美股 AI 盯盘与 3 秒买卖决策系统（Rust Workspace + VPS 后端 + Bun/Vite 8/Tauri 2 全平台客户端）。

## 性能栈

- **后端引擎**：Rust 2024 (`tokio` + `axum` + `reqwest 0.13` + `rusqlite 0.44` bundled)，Release 开启 `LTO + strip`，VPS 常驻内存约 20~50MB。
- **跨端前端**：**Bun** + **Vite 8 (Rolldown)** + **TypeScript 7** + **React 19** + **TradingView Lightweight Charts 5** + **Tauri 2**。

## 快捷脚本命令（推荐）

在仓库根目录直接运行 `make help` 查看全部快捷命令：

```bash
make check SYM="NVDA AAPL"   # 命令行 3 秒买卖判断
make dev                     # 一键启动后端 (:8080) + K 线前端 (:1420)
make server                  # 仅启动 VPS 后端 + 移动端 PWA
make test                    # Rust 单测 + 前端类型与构建全量验证
make build-server            # 编译 Release 后端/CLI 单二进制
make build-desktop           # 打包当前系统桌面端 (.dmg/.msi/.AppImage)
make build-android           # 打包 Android APK
make build-ios               # 打包 iOS (macOS + Xcode)
```

## 1. 配置环境变量

```bash
cp .env.example .env
# .env.example 已标注全部信息源（Finnhub / Brave / Alpaca / SEC / Telegram 等）官方申请地址
```

## 2. Phase 1：命令行 3 秒判断

```bash
cargo test
cargo run -p radar-cli -- check NVDA AAPL
```

## 3. Phase 2：VPS 24/7 盯盘后端 + 完整移动端 K 线 PWA

**方式 A：Docker Compose 一键部署（推荐，镜像自带完整 K 线 PWA，限制 256MB 内存）**

```bash
make docker-up       # 等价于 docker compose up -d --build
make docker-logs
```

**方式 B：单二进制 + systemd 裸机部署**

```bash
make build-web && make build-server
# 复制 target/release/radar-server、apps/mobile/dist、.env 与 deploy/radar-server.service 到 VPS
```

公网访问建议在 VPS 前面配 [deploy/Caddyfile.example](deploy/Caddyfile.example)（3 行自动 HTTPS）或 **Tailscale**；手机浏览器打开后点「添加到主屏幕」即可全屏当原生 App 使用。

### 核心自动化能力
- **美东定时扫描**：默认 `08:45 ET`（盘前）与 `16:30 ET`（盘后）全盘扫描自选股并推送；
- **盘中零 Token 到价监控**：默认每 15 分钟在 `08:00–17:30 ET` 核对现价，一旦**进入入场带 / 跌破止损位 / 突破目标位**立刻推送，零 LLM Token 消耗；
- **胜率回填**：在「胜率复盘」页一键核验历史 `BUY` 建议的止盈/止损命中率。

## 4. Phase 3：全平台客户端打包（macOS / Windows / Linux / Android / iOS / Web）

```bash
cd apps/mobile
bun install
bun run build          # Web / PWA 静态构建

# 桌面端（当前系统：macOS .dmg / Windows .msi / Linux .AppImage & .deb）
bun run build:desktop

# Android（.apk / .aab）
bun run init:android
bun run build:android

# iOS（需 macOS + Xcode）
bun run init:ios
bun run build:ios
```

推送 `v*` 标签或在 GitHub Actions 手动触发 [release.yml](.github/workflows/release.yml)，可自动云端打包 **Linux 后端二进制 + macOS/Windows/Linux 桌面端 + Android APK**。
