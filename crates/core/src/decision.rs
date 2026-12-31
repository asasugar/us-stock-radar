use std::env;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::Utc;
use chrono_tz::America::New_York;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::events::fetch_event_guardrails;
use crate::indicators::{analyze_technicals, build_trade_plan};
use crate::market::{fetch_us_daily_bars, fetch_us_market_regime};
use crate::models::{
    DecisionAction, DecisionCard, EventGuardrails, LlmVerdict, MarketRegime, MarketTrend,
    TechnicalSnapshot, TradePlan,
};

#[derive(Debug, Clone)]
pub struct DecisionConfig {
    pub openai_api_key: Option<String>,
    pub openai_base_url: String,
    pub openai_model: String,
    pub finnhub_api_key: Option<String>,
    pub sec_user_agent: String,
    pub max_bias_ema20_pct: f64,
    pub min_risk_reward: f64,
    pub earnings_lock_days: i64,
    pub high_vix_threshold: f64,
}

impl DecisionConfig {
    pub fn from_env() -> Self {
        let non_empty = |k: &str| {
            env::var(k)
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        let parse_f64 = |k: &str, default: f64| {
            non_empty(k)
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| v.is_finite())
                .unwrap_or(default)
        };
        let parse_i64 = |k: &str, default: i64| {
            non_empty(k)
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or(default)
        };

        Self {
            openai_api_key: non_empty("OPENAI_API_KEY"),
            openai_base_url: non_empty("OPENAI_BASE_URL")
                .unwrap_or_else(|| "https://api.openai.com/v1".to_string()),
            openai_model: non_empty("OPENAI_MODEL").unwrap_or_else(|| "gpt-4o-mini".to_string()),
            finnhub_api_key: non_empty("FINNHUB_API_KEY"),
            sec_user_agent: non_empty("SEC_USER_AGENT")
                .unwrap_or_else(|| "us-stock-radar/0.1 (contact@example.com)".to_string()),
            max_bias_ema20_pct: parse_f64("RADAR_MAX_BIAS_EMA20_PCT", 6.0),
            min_risk_reward: parse_f64("RADAR_MIN_RISK_REWARD", 2.0),
            earnings_lock_days: parse_i64("RADAR_EARNINGS_LOCK_DAYS", 3),
            high_vix_threshold: parse_f64("RADAR_HIGH_VIX_THRESHOLD", 25.0),
        }
    }
}

pub struct RadarEngine {
    client: Client,
    config: DecisionConfig,
}

impl RadarEngine {
    pub fn new(config: DecisionConfig) -> Result<Self> {
        let client = Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .context("failed to build HTTP client")?;
        Ok(Self { client, config })
    }

    /// Fetch daily OHLCV bars for chart rendering (TradingView Lightweight Charts / PWA).
    pub async fn fetch_chart_bars(
        &self,
        symbol: &str,
        range: &str,
    ) -> Result<(crate::models::QuoteSnapshot, Vec<crate::models::OhlcvBar>)> {
        fetch_us_daily_bars(&self.client, symbol, range).await
    }

    /// Execute the 3-layer US stock buy/sell decision funnel.
    pub async fn analyze(&self, symbol: &str) -> Result<DecisionCard> {
        let clean = symbol.trim().to_uppercase();
        let mut warnings = Vec::new();

        // Parallel fetch: stock bars + market regime + event guardrails
        let mut regime_warnings = Vec::new();
        let mut event_warnings = Vec::new();

        let (stock_res, regime, events) = tokio::join!(
            fetch_us_daily_bars(&self.client, &clean, "1y"),
            fetch_us_market_regime(
                &self.client,
                self.config.high_vix_threshold,
                &mut regime_warnings
            ),
            fetch_event_guardrails(
                &self.client,
                &clean,
                &self.config.sec_user_agent,
                self.config.finnhub_api_key.as_deref(),
                self.config.earnings_lock_days,
                &mut event_warnings,
            ),
        );

        warnings.extend(regime_warnings);
        warnings.extend(event_warnings);

        let (quote, bars) = stock_res?;
        let technical = analyze_technicals(&bars, quote.price, self.config.max_bias_ema20_pct)?;
        let trade_plan = build_trade_plan(&technical, quote.price, self.config.min_risk_reward);

        // Deterministic baseline verdict (works even with zero LLM key)
        let (base_action, base_conf, mut bull_points, mut bear_points, base_one_liner) =
            deterministic_verdict(&regime, &technical, &trade_plan, &events);

        // Layer 3: Optional OpenAI-compatible Bull vs Bear adversarial review
        let (proposed_action, confidence, one_liner, llm_used, llm_model) =
            if let Some(api_key) = self.config.openai_api_key.as_deref() {
                match self
                    .call_llm_verdict(
                        api_key,
                        &clean,
                        quote.price,
                        &regime,
                        &technical,
                        &trade_plan,
                        &events,
                    )
                    .await
                {
                    Ok(v) => {
                        if !v.bull_points.is_empty() {
                            bull_points = v.bull_points;
                        }
                        if !v.bear_points.is_empty() {
                            bear_points = v.bear_points;
                        }
                        (
                            v.action,
                            v.confidence.min(100),
                            v.one_liner,
                            true,
                            Some(v.model),
                        )
                    }
                    Err(e) => {
                        warnings.push(format!("LLM verdict degraded to deterministic rules: {e}"));
                        (base_action, base_conf, base_one_liner, false, None)
                    }
                }
            } else {
                warnings.push(
                    "OPENAI_API_KEY not set: using deterministic Layer 1+2 rules only".to_string(),
                );
                (base_action, base_conf, base_one_liner, false, None)
            };

        // Hard Risk Override in Rust code (never allow LLM to bypass discipline guardrails)
        let (final_action, override_reasons) = apply_risk_override(
            proposed_action,
            &regime,
            &technical,
            &trade_plan,
            &events,
            &self.config,
        );
        let overridden_by_guardrail = final_action != proposed_action;

        let now_utc = Utc::now();
        let market_time_et = now_utc
            .with_timezone(&New_York)
            .format("%Y-%m-%d %H:%M:%S %Z")
            .to_string();

        let digest_input = serde_json::json!({
            "symbol": &clean,
            "price": quote.price,
            "last_close": technical.last_close,
            "ema20": technical.ema20,
            "ema50": technical.ema50,
            "rsi14": technical.rsi14,
            "atr14": technical.atr14,
            "rr": trade_plan.risk_reward,
            "regime": regime.trend,
            "earnings_lock": events.earnings_lock,
            "action": final_action,
        });
        let run_digest = compute_run_digest(&digest_input.to_string());

        Ok(DecisionCard {
            symbol: clean,
            generated_at_utc: now_utc,
            market_time_et,
            action: final_action,
            confidence,
            overridden_by_guardrail,
            override_reasons,
            one_liner,
            quote,
            regime,
            technical,
            trade_plan,
            events,
            bull_points,
            bear_points,
            llm_used,
            llm_model,
            data_warnings: warnings,
            run_digest,
        })
    }

    #[allow(clippy::too_many_arguments)]
    async fn call_llm_verdict(
        &self,
        api_key: &str,
        symbol: &str,
        price: f64,
        regime: &MarketRegime,
        tech: &TechnicalSnapshot,
        plan: &TradePlan,
        events: &EventGuardrails,
    ) -> Result<LlmVerdict> {
        let prompt_payload = serde_json::json!({
            "symbol": symbol,
            "spot_price": price,
            "market_regime": regime,
            "technical": tech,
            "mechanical_trade_plan": plan,
            "event_guardrails": events,
        });

        let system_prompt = concat!(
            "You are a disciplined US equity swing-trading decision committee ",
            "(Bull Analyst vs Bear Analyst + Risk Manager). ",
            "All prices, indicators, and risk/reward numbers are pre-computed by a deterministic engine; ",
            "NEVER invent or alter price levels. ",
            "Return STRICT JSON only with keys: ",
            "action (BUY | WAIT_PULLBACK | SELL_REDUCE | AVOID), ",
            "confidence (integer 0-100), ",
            "bull_points (array of 2 concise Chinese bullets), ",
            "bear_points (array of 2 concise Chinese bullets), ",
            "catalyst (concise Chinese string), ",
            "invalidation_reason (concise Chinese string), ",
            "one_liner (one concise Chinese actionable conclusion)."
        );

        #[derive(Serialize)]
        struct ChatReq<'a> {
            model: &'a str,
            temperature: f32,
            response_format: serde_json::Value,
            messages: Vec<serde_json::Value>,
        }

        #[derive(Deserialize)]
        struct ChatResp {
            choices: Vec<ChatChoice>,
        }

        #[derive(Deserialize)]
        struct ChatChoice {
            message: ChatMessage,
        }

        #[derive(Deserialize)]
        struct ChatMessage {
            content: String,
        }

        #[derive(Deserialize)]
        struct RawVerdict {
            action: DecisionAction,
            confidence: u8,
            #[serde(default)]
            bull_points: Vec<String>,
            #[serde(default)]
            bear_points: Vec<String>,
            #[serde(default)]
            catalyst: String,
            #[serde(default)]
            invalidation_reason: String,
            #[serde(default)]
            one_liner: String,
        }

        let endpoint = format!(
            "{}/chat/completions",
            self.config.openai_base_url.trim_end_matches('/')
        );
        let req = ChatReq {
            model: &self.config.openai_model,
            temperature: 0.1,
            response_format: serde_json::json!({ "type": "json_object" }),
            messages: vec![
                serde_json::json!({ "role": "system", "content": system_prompt }),
                serde_json::json!({ "role": "user", "content": prompt_payload.to_string() }),
            ],
        };

        let resp: ChatResp = self
            .client
            .post(&endpoint)
            .bearer_auth(api_key)
            .json(&req)
            .send()
            .await
            .context("LLM HTTP request failed")?
            .error_for_status()
            .context("LLM returned non-2xx status")?
            .json()
            .await
            .context("failed to parse LLM response envelope")?;

        let content = resp
            .choices
            .into_iter()
            .next()
            .map(|c| c.message.content)
            .context("LLM returned empty choices")?;

        let raw: RawVerdict = serde_json::from_str(content.trim())
            .with_context(|| format!("LLM did not return valid JSON verdict: {content}"))?;

        Ok(LlmVerdict {
            action: raw.action,
            confidence: raw.confidence,
            bull_points: raw.bull_points,
            bear_points: raw.bear_points,
            catalyst: raw.catalyst,
            invalidation_reason: raw.invalidation_reason,
            one_liner: if raw.one_liner.is_empty() {
                "请结合关键点位与风控护栏执行。".to_string()
            } else {
                raw.one_liner
            },
            model: self.config.openai_model.clone(),
        })
    }
}

pub fn deterministic_verdict(
    regime: &MarketRegime,
    tech: &TechnicalSnapshot,
    plan: &TradePlan,
    events: &EventGuardrails,
) -> (DecisionAction, u8, Vec<String>, Vec<String>, String) {
    let mut bull = Vec::new();
    let mut bear = Vec::new();

    if tech.bullish_structure {
        bull.push(format!(
            "中期多头结构成立：现价高于 EMA50({:.2}) 且 EMA20({:.2}) >= EMA50",
            tech.ema50, tech.ema20
        ));
    } else {
        bear.push(format!(
            "趋势偏弱：现价或 EMA20({:.2}) 位于 EMA50({:.2}) 下方",
            tech.ema20, tech.ema50
        ));
    }

    if plan.rr_pass {
        bull.push(format!(
            "盈亏比达标：R:R = {:.2}:1（止损 -{:.1}% / 目标 +{:.1}%）",
            plan.risk_reward, plan.risk_pct, plan.reward_pct
        ));
    } else {
        bear.push(format!(
            "盈亏比不足：当前 R:R = {:.2}:1，不满足 >= 2:1 纪律",
            plan.risk_reward
        ));
    }

    if tech.overextended {
        bear.push(format!(
            "短期乖离过大：偏离 EMA20 达 {:+.2}%，RSI(14)={:.1}，严禁追高",
            tech.bias_ema20_pct, tech.rsi14
        ));
    } else {
        bull.push(format!(
            "位置克制：偏离 EMA20 {:+.2}%，RSI(14)={:.1}，未过热",
            tech.bias_ema20_pct, tech.rsi14
        ));
    }

    if regime.high_vix {
        bear.push(format!(
            "大盘波动率偏高：VIX = {:.2}，须控制仓位",
            regime.vix.unwrap_or(0.0)
        ));
    }
    if events.earnings_lock {
        bear.push("临近财报发布窗口，存在跳空风险".to_string());
    }
    if events.filing_alert {
        bear.push("近 7 日存在 SEC 8-K / Form 4 公告，请核查内容".to_string());
    }

    let action = if !tech.bullish_structure && tech.last_close < tech.ema50 {
        DecisionAction::SellReduce
    } else if events.earnings_lock || regime.trend == MarketTrend::Bearish {
        DecisionAction::Avoid
    } else if tech.bullish_structure && !tech.overextended && plan.rr_pass && !regime.high_vix {
        DecisionAction::Buy
    } else {
        DecisionAction::WaitPullback
    };

    let one_liner = match action {
        DecisionAction::Buy => format!(
            "多头结构清晰且盈亏比 {:.2}:1，可在 ${:.2}-${:.2} 分批低吸，跌破 ${:.2} 止损。",
            plan.risk_reward, plan.entry_low, plan.entry_high, plan.stop_loss
        ),
        DecisionAction::WaitPullback => format!(
            "暂不追高，耐心等待回踩 ${:.2}-${:.2} 支撑带再评估介入。",
            plan.entry_low, plan.entry_high
        ),
        DecisionAction::SellReduce => format!(
            "中期趋势走弱（低于 EMA50 ${:.2}），建议反弹减仓或严守 ${:.2} 止损。",
            tech.ema50, plan.stop_loss
        ),
        DecisionAction::Avoid => {
            "触发大盘空头或财报事件护栏，短期高波动，建议先回避。".to_string()
        }
    };

    (action, tech.technical_score, bull, bear, one_liner)
}

/// Deterministic Rust Risk Override: hard guardrails always supersede an optimistic LLM BUY.
pub fn apply_risk_override(
    proposed: DecisionAction,
    regime: &MarketRegime,
    tech: &TechnicalSnapshot,
    plan: &TradePlan,
    events: &EventGuardrails,
    config: &DecisionConfig,
) -> (DecisionAction, Vec<String>) {
    let mut reasons = Vec::new();
    let mut action = proposed;

    if action == DecisionAction::Buy {
        if events.earnings_lock {
            reasons.push(format!(
                "触发财报护栏（<= {} 天内发财报），禁止新开仓",
                config.earnings_lock_days
            ));
            action = DecisionAction::Avoid;
        }
        if tech.overextended {
            reasons.push(format!(
                "乖离率 {:+.2}% 超出上限 {:.1}% 或 RSI {:.1} 过热，禁止追高",
                tech.bias_ema20_pct, config.max_bias_ema20_pct, tech.rsi14
            ));
            if action == DecisionAction::Buy {
                action = DecisionAction::WaitPullback;
            }
        }
        if !plan.rr_pass {
            reasons.push(format!(
                "机械盈亏比 {:.2}:1 低于门槛 {:.1}:1，降级为等待回踩",
                plan.risk_reward, config.min_risk_reward
            ));
            if action == DecisionAction::Buy {
                action = DecisionAction::WaitPullback;
            }
        }
        if regime.trend == MarketTrend::Bearish {
            reasons.push("SPY 处于空头结构，逆势做多降级为观望".to_string());
            if action == DecisionAction::Buy {
                action = DecisionAction::WaitPullback;
            }
        }
        if !tech.bullish_structure {
            reasons.push("个股未站稳多头结构（EMA20/EMA50），禁止直接买入".to_string());
            if action == DecisionAction::Buy {
                action = DecisionAction::WaitPullback;
            }
        }
    }

    (action, reasons)
}

fn compute_run_digest(payload: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(payload.as_bytes());
    let bytes = hasher.finalize();
    bytes[..8].iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_config() -> DecisionConfig {
        DecisionConfig {
            openai_api_key: None,
            openai_base_url: "https://api.openai.com/v1".into(),
            openai_model: "gpt-4o-mini".into(),
            finnhub_api_key: None,
            sec_user_agent: "test".into(),
            max_bias_ema20_pct: 6.0,
            min_risk_reward: 2.0,
            earnings_lock_days: 3,
            high_vix_threshold: 25.0,
        }
    }

    #[test]
    fn risk_override_blocks_buy_during_earnings_lock() {
        let cfg = sample_config();
        let regime = MarketRegime {
            spy_price: Some(600.0),
            spy_ema20: Some(590.0),
            spy_ema50: Some(580.0),
            qqq_price: Some(520.0),
            qqq_ema20: Some(510.0),
            vix: Some(15.0),
            high_vix: false,
            trend: MarketTrend::Bullish,
            summary: String::new(),
        };
        let tech = TechnicalSnapshot {
            bars_analyzed: 120,
            last_close: 130.0,
            ema20: 128.0,
            ema50: 120.0,
            ema200: Some(105.0),
            rsi14: 56.0,
            atr14: 3.5,
            atr_pct: 2.69,
            vwap20: 128.5,
            bias_ema20_pct: 1.56,
            volume_ratio_20: 1.1,
            swing_low_10: 124.0,
            swing_high_20: 142.0,
            bullish_structure: true,
            overextended: false,
            technical_score: 82,
        };
        let plan = TradePlan {
            entry_low: 127.0,
            entry_high: 131.0,
            stop_loss: 123.5,
            take_profit: 142.0,
            risk_reward: 2.36,
            risk_pct: 4.2,
            reward_pct: 10.0,
            rr_pass: true,
        };
        let events = EventGuardrails {
            next_earnings_date: Some("2026-02-01".into()),
            days_to_earnings: Some(2),
            earnings_lock: true,
            recent_sec_filings: vec![],
            filing_alert: false,
            recent_news: vec![],
            flags: vec!["EARNINGS_LOCK".into()],
        };

        let (final_action, reasons) =
            apply_risk_override(DecisionAction::Buy, &regime, &tech, &plan, &events, &cfg);
        assert_eq!(final_action, DecisionAction::Avoid);
        assert!(!reasons.is_empty());
    }
}
