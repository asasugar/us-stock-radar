# us-stock-radar

纯美股 AI 盯盘与 3 秒买卖决策引擎（Rust Workspace）。

## 核心设计（三层决策漏斗）

1. **Layer 1：美股大盘与事件硬护栏（Rust，0 Token）**
   - 自动拉取 `SPY` / `QQQ` / `^VIX` 判断大盘多空与波动率环境；
   - 接入免费官方 **SEC EDGAR API** 检查近 7 日 `8-K` / `Form 4` 公告；
   - 可选接入 **Finnhub** 财报日历与公司新闻，临近财报自动触发 `EARNINGS_LOCK`。
2. **Layer 2：技术面与机械点位引擎（Rust，0 Token）**
   - 确定性计算 EMA20/50/200、RSI(14)、Wilder ATR(14)、20 日 VWAP、乖离率与量比；
   - 机械生成**入场带、止损位、目标位与盈亏比（R:R）**，不让大模型编造价位。
3. **Layer 3：多空对抗 LLM 终审 + 代码层风控覆写（Risk Override）**
   - 可选调用 OpenAI 兼容模型做 Bull vs Bear 对抗终审；
   - 命中硬护栏（财报锁、乖离过高、盈亏比 < 2:1、空头趋势）时，由 Rust 代码强制降级，不盲信 LLM；
   - 每次分析生成不可变 SHA-256 `run_digest`，便于复盘审计。

## 快速开始

```bash
# 1. 可选：复制配置模板（不配任何 Key 也能先跑通 Layer 1+2 规则引擎）
cp .env.example .env

# 2. 运行测试
cargo test

# 3. 3 秒查看美股买卖决策卡片
cargo run -p radar-cli -- check NVDA AAPL

# 输出结构化 JSON（供后续 VPS Server / Tauri 2 APK 消费）
cargo run -p radar-cli -- check NVDA --json
```

## 演进路线

- [x] **Phase 1**：`crates/core` + `crates/cli`（行情 + SEC + 指标 + 三层买卖漏斗 + 风控覆写）
- [ ] **Phase 2**：`crates/server`（VPS 24/7 定时/异动盯盘 + SQLite 胜率回填 + Telegram 推送）
- [ ] **Phase 3**：`apps/mobile`（Tauri 2 + React + TradingView Lightweight Charts → Android APK）
