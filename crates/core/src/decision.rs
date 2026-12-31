use std::env;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::Utc;
use chrono_tz::America::New_York;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::events::{detect_upcoming_macro_events, fetch_event_guardrails};
use crate::indicators::{
    analyze_technicals, build_position_context, build_trade_plan, run_rule_backtest,
};
use crate::market::{
    fetch_us_analyst_consensus, fetch_us_daily_bars, fetch_us_fundamentals,
    fetch_us_market_regime, fetch_us_options_sentiment, fetch_us_sector_context,
};
use crate::models::{
    AnalystConsensus, DecisionAction, DecisionCard, EventGuardrails, FundamentalsSnapshot,
    LlmVerdict, MarketRegime, MarketTrend, OptionsSentiment, PositionContext, ProviderCallMetric,
    RuleBacktestStats, SectorContext, StrategyVote, TechnicalSnapshot, TradePlan,
    WatchlistRankItem,
};
use crate::telemetry::metric_from_response;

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

    pub async fn fetch_chart_bars(
        &self,
        symbol: &str,
        range: &str,
    ) -> Result<(crate::models::QuoteSnapshot, Vec<crate::models::OhlcvBar>)> {
        fetch_us_daily_bars(&self.client, symbol, range).await
    }

    /// Execute the 3-layer US stock buy/sell decision funnel (flat / no position).
    pub async fn analyze(&self, symbol: &str) -> Result<DecisionCard> {
        self.analyze_with_position(symbol, None, None).await
    }

    /// Execute the 3-layer funnel with optional existing position cost & share count.
    pub async fn analyze_with_position(
        &self,
        symbol: &str,
        avg_cost: Option<f64>,
        shares: Option<f64>,
    ) -> Result<DecisionCard> {
        let clean = symbol.trim().to_uppercase();
        let mut warnings = Vec::new();
        let mut regime_warnings = Vec::new();
        let mut event_warnings = Vec::new();

        // Parallel fetch: 2y daily bars (for weekly EMA & 2y rule backtest) + regime + events + fundamentals + analyst consensus
        let (stock_res, regime_tuple, events, (fundamentals, finnhub_metric), analyst_consensus) = tokio::join!(
            fetch_us_daily_bars(&self.client, &clean, "2y"),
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
            fetch_us_fundamentals(
                &self.client,
                &clean,
                self.config.finnhub_api_key.as_deref(),
            ),
            fetch_us_analyst_consensus(
                &self.client,
                &clean,
                self.config.finnhub_api_key.as_deref(),
            ),
        );

        warnings.extend(regime_warnings);
        warnings.extend(event_warnings);

        let mut api_calls: Vec<ProviderCallMetric> = Vec::new();
        api_calls.push(ProviderCallMetric {
            provider: "yahoo_finance".to_string(),
            ok: stock_res.is_ok(),
            rate_limited: false,
            rl_limit: None,
            rl_remaining: None,
            rl_reset_epoch: None,
            prompt_tokens: None,
            completion_tokens: None,
        });
        api_calls.push(ProviderCallMetric {
            provider: "sec_edgar".to_string(),
            ok: !warnings.iter().any(|w| w.contains("SEC EDGAR")),
            rate_limited: false,
            rl_limit: None,
            rl_remaining: None,
            rl_reset_epoch: None,
            prompt_tokens: None,
            completion_tokens: None,
        });
        if let Some(m) = finnhub_metric {
            api_calls.push(m);
        }

        let (quote, bars) = stock_res?;
        let (regime, spy_bars, qqq_bars) = regime_tuple;

        // Fail-open near-term options sentiment & US sector ETF relative strength
        let (options, sector) = tokio::join!(
            fetch_us_options_sentiment(&self.client, &clean, quote.price),
            fetch_us_sector_context(
                &self.client,
                &clean,
                &bars,
                self.config.finnhub_api_key.as_deref(),
            ),
        );

        let technical = analyze_technicals(
            &bars,
            quote.price,
            self.config.max_bias_ema20_pct,
            spy_bars.as_deref(),
            qqq_bars.as_deref(),
        )?;
        let trade_plan = build_trade_plan(&technical, quote.price, self.config.min_risk_reward);
        let backtest = run_rule_backtest(
            &bars,
            self.config.max_bias_ema20_pct,
            self.config.min_risk_reward,
            20,
        );
        let position = avg_cost
            .filter(|&c| c > 0.0 && c.is_finite())
            .map(|c| build_position_context(c, shares, quote.price, &technical, &trade_plan));
        let strategy_votes = build_strategy_votes(
            &regime,
            &technical,
            &trade_plan,
            &events,
            fundamentals.as_ref(),
            options.as_ref(),
            sector.as_ref(),
            analyst_consensus.as_ref(),
        );

        let (base_action, base_conf, mut bull_points, mut bear_points, base_one_liner) =
            deterministic_verdict(&regime, &technical, &trade_plan, &events, position.as_ref());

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
                        position.as_ref(),
                        options.as_ref(),
                        fundamentals.as_ref(),
                        sector.as_ref(),
                        analyst_consensus.as_ref(),
                        &strategy_votes,
                        backtest.as_ref(),
                    )
                    .await
                {
                    Ok((v, llm_metric)) => {
                        api_calls.push(llm_metric);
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
                        api_calls.push(crate::telemetry::metric_error("llm"));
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

        // Hard Risk Override in Rust code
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
            "weekly": technical.weekly_trend,
            "rs20": technical.rs_vs_spy_20d_pct,
            "rsi14": technical.rsi14,
            "atr14": technical.atr14,
            "rr": trade_plan.risk_reward,
            "regime": regime.trend,
            "earnings_lock": events.earnings_lock,
            "macro_alert": events.macro_alert,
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
            position,
            options,
            fundamentals,
            sector,
            analyst_consensus,
            strategy_votes,
            backtest,
            bull_points,
            bear_points,
            llm_used,
            llm_model,
            api_calls,
            data_warnings: warnings,
            run_digest,
        })
    }

    /// Zero-token parallel scan of watchlist tickers ranked by actionable opportunity.
    pub async fn rank_watchlist(&self, symbols: &[String]) -> Vec<WatchlistRankItem> {
        let unique: Vec<String> = {
            let mut seen = std::collections::HashSet::new();
            symbols
                .iter()
                .map(|s| s.trim().to_uppercase())
                .filter(|s| !s.is_empty() && seen.insert(s.clone()))
                .collect()
        };
        if unique.is_empty() {
            return Vec::new();
        }

        let mut regime_warnings = Vec::new();
        let (regime, spy_bars, qqq_bars) = fetch_us_market_regime(
            &self.client,
            self.config.high_vix_threshold,
            &mut regime_warnings,
        )
        .await;
        let macro_events = detect_upcoming_macro_events(Utc::now().date_naive());
        let macro_alert = !macro_events.is_empty();

        let regime = std::sync::Arc::new(regime);
        let spy_bars = std::sync::Arc::new(spy_bars);
        let qqq_bars = std::sync::Arc::new(qqq_bars);
        let macro_events = std::sync::Arc::new(macro_events);

        let mut join_set = tokio::task::JoinSet::new();
        for sym in unique {
            let client = self.client.clone();
            let cfg = self.config.clone();
            let regime = regime.clone();
            let spy_bars = spy_bars.clone();
            let qqq_bars = qqq_bars.clone();
            let macro_events = macro_events.clone();

            join_set.spawn(async move {
                let (quote, bars) = fetch_us_daily_bars(&client, &sym, "1y").await.ok()?;
                let tech = analyze_technicals(
                    &bars,
                    quote.price,
                    cfg.max_bias_ema20_pct,
                    spy_bars.as_deref(),
                    qqq_bars.as_deref(),
                )
                .ok()?;
                let plan = build_trade_plan(&tech, quote.price, cfg.min_risk_reward);

                let mut flags = Vec::new();
                if macro_alert {
                    flags.push("MACRO_48H".to_string());
                }
                if tech.overextended {
                    flags.push("OVEREXTENDED".to_string());
                }
                if !plan.rr_pass {
                    flags.push("LOW_RR".to_string());
                }
                if tech.weekly_trend == MarketTrend::Bearish {
                    flags.push("WEEKLY_BEAR".to_string());
                }
                if regime.high_vix {
                    flags.push("HIGH_VIX".to_string());
                }

                let events = EventGuardrails {
                    next_earnings_date: None,
                    days_to_earnings: None,
                    earnings_lock: false,
                    macro_events: (*macro_events).clone(),
                    macro_alert,
                    recent_sec_filings: Vec::new(),
                    filing_alert: false,
                    insider_buy_detected: false,
                    insider_sell_detected: false,
                    recent_news: Vec::new(),
                    flags: flags.clone(),
                };

                let (base_action, _, _, _, one_liner) =
                    deterministic_verdict(&regime, &tech, &plan, &events, None);
                let (action, _) =
                    apply_risk_override(base_action, &regime, &tech, &plan, &events, &cfg);

                let distance_to_entry_pct = if quote.price >= plan.entry_low
                    && quote.price <= plan.entry_high
                {
                    0.0
                } else if quote.price > plan.entry_high && plan.entry_high > 0.0 {
                    (((quote.price - plan.entry_high) / plan.entry_high) * 10000.0).round() / 100.0
                } else if plan.entry_low > 0.0 {
                    -(((plan.entry_low - quote.price) / plan.entry_low) * 10000.0).round() / 100.0
                } else {
                    0.0
                };

                Some(WatchlistRankItem {
                    symbol: sym,
                    price: quote.price,
                    change_pct: quote.change_pct,
                    action,
                    technical_score: tech.technical_score,
                    risk_reward: plan.risk_reward,
                    distance_to_entry_pct,
                    rs_vs_spy_20d_pct: tech.rs_vs_spy_20d_pct,
                    weekly_trend: tech.weekly_trend,
                    one_liner,
                    guardrail_flags: flags,
                })
            });
        }

        let mut results = Vec::new();
        while let Some(res) = join_set.join_next().await {
            if let Ok(Some(item)) = res {
                results.push(item);
            }
        }

        let action_rank = |a: DecisionAction| match a {
            DecisionAction::Buy => 0u8,
            DecisionAction::WaitPullback => 1u8,
            DecisionAction::Avoid => 2u8,
            DecisionAction::SellReduce => 3u8,
        };

        results.sort_by(|a, b| {
            action_rank(a.action)
                .cmp(&action_rank(b.action))
                .then_with(|| b.technical_score.cmp(&a.technical_score))
                .then_with(|| {
                    b.risk_reward
                        .partial_cmp(&a.risk_reward)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .then_with(|| a.symbol.cmp(&b.symbol))
        });

        results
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
        position: Option<&PositionContext>,
        options: Option<&OptionsSentiment>,
        fundamentals: Option<&FundamentalsSnapshot>,
        sector: Option<&SectorContext>,
        analyst_consensus: Option<&AnalystConsensus>,
        strategy_votes: &[StrategyVote],
        backtest: Option<&RuleBacktestStats>,
    ) -> Result<(LlmVerdict, ProviderCallMetric)> {
        let prompt_payload = serde_json::json!({
            "symbol": symbol,
            "spot_price": price,
            "market_regime": regime,
            "technical": tech,
            "mechanical_trade_plan": plan,
            "event_guardrails": events,
            "existing_position": position,
            "options_sentiment": options,
            "fundamentals": fundamentals,
            "sector_context": sector,
            "analyst_consensus": analyst_consensus,
            "committee_strategy_votes": strategy_votes,
            "historical_rule_backtest": backtest,
        });

        let system_prompt = concat!(
            "You are a disciplined US equity swing-trading decision committee ",
            "(Bull Analyst vs Bear Analyst + Risk Manager). ",
            "All prices, indicators, relative strength, options ratios, backtest stats, and R:R numbers are pre-computed; ",
            "NEVER invent or alter price levels. ",
            "If existing_position is present, factor in unrealized PnL and trailing stop management. ",
            "Return STRICT JSON only with keys: ",
            "action (BUY | WAIT_PULLBACK | SELL_REDUCE | AVOID), ",
            "confidence (integer 0-100), ",
            "bull_points (array of 2 concise English bullets), ",
            "bear_points (array of 2 concise English bullets), ",
            "catalyst (concise English string), ",
            "invalidation_reason (concise English string), ",
            "one_liner (one concise English actionable conclusion)."
        );

        #[derive(Serialize)]
        struct ChatReq<'a> {
            model: &'a str,
            temperature: f32,
            response_format: serde_json::Value,
            messages: Vec<serde_json::Value>,
        }

        #[derive(Deserialize)]
        struct ChatUsage {
            prompt_tokens: Option<i64>,
            completion_tokens: Option<i64>,
        }

        #[derive(Deserialize)]
        struct ChatResp {
            choices: Vec<ChatChoice>,
            usage: Option<ChatUsage>,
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

        let http_resp = self
            .client
            .post(&endpoint)
            .bearer_auth(api_key)
            .json(&req)
            .send()
            .await
            .context("LLM HTTP request failed")?;

        let mut llm_metric = metric_from_response("llm", http_resp.status(), http_resp.headers());
        let resp: ChatResp = http_resp
            .error_for_status()
            .context("LLM returned non-2xx status")?
            .json()
            .await
            .context("failed to parse LLM response envelope")?;

        if let Some(u) = resp.usage {
            llm_metric.prompt_tokens = u.prompt_tokens;
            llm_metric.completion_tokens = u.completion_tokens;
        }

        let content = resp
            .choices
            .into_iter()
            .next()
            .map(|c| c.message.content)
            .context("LLM returned empty choices")?;

        let raw: RawVerdict = serde_json::from_str(content.trim())
            .with_context(|| format!("LLM did not return valid JSON verdict: {content}"))?;

        Ok((
            LlmVerdict {
                action: raw.action,
                confidence: raw.confidence,
                bull_points: raw.bull_points,
                bear_points: raw.bear_points,
                catalyst: raw.catalyst,
                invalidation_reason: raw.invalidation_reason,
                one_liner: if raw.one_liner.is_empty() {
                    "Follow key levels and hard risk guardrails.".to_string()
                } else {
                    raw.one_liner
                },
                model: self.config.openai_model.clone(),
            },
            llm_metric,
        ))
    }
}

pub fn deterministic_verdict(
    regime: &MarketRegime,
    tech: &TechnicalSnapshot,
    plan: &TradePlan,
    events: &EventGuardrails,
    position: Option<&PositionContext>,
) -> (DecisionAction, u8, Vec<String>, Vec<String>, String) {
    let mut bull = Vec::new();
    let mut bear = Vec::new();

    if tech.bullish_structure {
        bull.push(format!(
            "Bullish daily structure (weekly: {:?}): price above EMA50 ({:.2}) and EMA20 ({:.2}) >= EMA50",
            tech.weekly_trend, tech.ema50, tech.ema20
        ));
    } else {
        bear.push(format!(
            "Weak trend (weekly: {:?}): price or EMA20 ({:.2}) is below EMA50 ({:.2})",
            tech.weekly_trend, tech.ema20, tech.ema50
        ));
    }

    if let Some(rs20) = tech.rs_vs_spy_20d_pct {
        if rs20 >= 2.0 {
            bull.push(format!("Outperforming SPY by {:+.2}% over 20d (strong RS)", rs20));
        } else if rs20 <= -5.0 {
            bear.push(format!("Lagging SPY by {:+.2}% over 20d (weak relative strength)", rs20));
        }
    }

    if plan.rr_pass {
        bull.push(format!(
            "Risk/reward passes discipline: R:R = {:.2}:1 (stop -{:.1}% / target +{:.1}%)",
            plan.risk_reward, plan.risk_pct, plan.reward_pct
        ));
    } else {
        bear.push(format!(
            "Insufficient R:R: {:.2}:1 is below the minimum reward-to-risk threshold",
            plan.risk_reward
        ));
    }

    if tech.overextended {
        bear.push(format!(
            "Overextended above EMA20 ({:+.2}%) or RSI(14)={:.1}; do not chase",
            tech.bias_ema20_pct, tech.rsi14
        ));
    }
    if events.insider_buy_detected {
        bull.push("Open-market insider buying (Form 4 code P) detected in last 7d".to_string());
    }
    if events.insider_sell_detected {
        bear.push("Recent insider selling (Form 4 code S) detected in last 7d".to_string());
    }
    if events.macro_alert {
        bear.push("High-impact US macro event (FOMC/NFP) within 48h".to_string());
    }
    if regime.high_vix {
        bear.push(format!(
            "Elevated market volatility: VIX = {:.2}; size defensively",
            regime.vix.unwrap_or(0.0)
        ));
    }
    if events.earnings_lock {
        bear.push("Upcoming earnings window carries high gap risk".to_string());
    }

    let action = if !tech.bullish_structure && tech.last_close < tech.ema50 {
        DecisionAction::SellReduce
    } else if events.earnings_lock || regime.trend == MarketTrend::Bearish {
        DecisionAction::Avoid
    } else if tech.bullish_structure
        && tech.weekly_trend != MarketTrend::Bearish
        && !tech.overextended
        && plan.rr_pass
        && !regime.high_vix
    {
        DecisionAction::Buy
    } else {
        DecisionAction::WaitPullback
    };

    let one_liner = if let Some(pos) = position {
        pos.advice.clone()
    } else {
        match action {
            DecisionAction::Buy => format!(
                "Bullish structure with {:.2}:1 R:R. Scale in near ${:.2}-${:.2} with hard stop at ${:.2}.",
                plan.risk_reward, plan.entry_low, plan.entry_high, plan.stop_loss
            ),
            DecisionAction::WaitPullback => format!(
                "Do not chase spot. Wait for a pullback into ${:.2}-${:.2} support before entering.",
                plan.entry_low, plan.entry_high
            ),
            DecisionAction::SellReduce => format!(
                "Mid-term trend weakened below EMA50 (${:.2}). Trim on bounces or defend ${:.2} stop.",
                tech.ema50, plan.stop_loss
            ),
            DecisionAction::Avoid => {
                "Bearish market regime or earnings lock active. Stay aside until volatility clears."
                    .to_string()
            }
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
                "Earnings lock triggered (<= {} days to earnings); new longs blocked",
                config.earnings_lock_days
            ));
            action = DecisionAction::Avoid;
        }
        if tech.weekly_trend == MarketTrend::Bearish {
            reasons.push("Weekly trend is Bearish; avoid buying daily bounces against weekly downtrend".to_string());
            if action == DecisionAction::Buy {
                action = DecisionAction::WaitPullback;
            }
        }
        if tech.rs_vs_spy_20d_pct.is_some_and(|rs| rs <= -8.0) {
            reasons.push(format!(
                "Severe relative weakness vs SPY ({:+.1}% over 20d); downgraded to WAIT_PULLBACK",
                tech.rs_vs_spy_20d_pct.unwrap_or(0.0)
            ));
            if action == DecisionAction::Buy {
                action = DecisionAction::WaitPullback;
            }
        }
        if tech.overextended {
            reasons.push(format!(
                "EMA20 bias {:+.2}% exceeds {:.1}% cap or RSI {:.1} overheated; chasing blocked",
                tech.bias_ema20_pct, config.max_bias_ema20_pct, tech.rsi14
            ));
            if action == DecisionAction::Buy {
                action = DecisionAction::WaitPullback;
            }
        }
        if !plan.rr_pass {
            reasons.push(format!(
                "Mechanical R:R {:.2}:1 is below {:.1}:1 minimum; downgraded to WAIT_PULLBACK",
                plan.risk_reward, config.min_risk_reward
            ));
            if action == DecisionAction::Buy {
                action = DecisionAction::WaitPullback;
            }
        }
        if regime.trend == MarketTrend::Bearish {
            reasons.push("SPY regime is Bearish; counter-trend BUY downgraded".to_string());
            if action == DecisionAction::Buy {
                action = DecisionAction::WaitPullback;
            }
        }
        if !tech.bullish_structure {
            reasons.push(
                "Ticker lacks bullish EMA20/EMA50 structure; direct BUY blocked".to_string(),
            );
            if action == DecisionAction::Buy {
                action = DecisionAction::WaitPullback;
            }
        }
    }

    (action, reasons)
}

/// Deterministic 4-perspective investment committee votes (zero extra LLM tokens).
#[allow(clippy::too_many_arguments)]
pub fn build_strategy_votes(
    regime: &MarketRegime,
    tech: &TechnicalSnapshot,
    plan: &TradePlan,
    events: &EventGuardrails,
    fundamentals: Option<&FundamentalsSnapshot>,
    options: Option<&OptionsSentiment>,
    sector: Option<&SectorContext>,
    analyst_consensus: Option<&AnalystConsensus>,
) -> Vec<StrategyVote> {
    // 1. Trend Momentum
    let (trend_stance, trend_reason) = if tech.bullish_structure
        && tech.weekly_trend != MarketTrend::Bearish
        && (tech.macd_bullish || tech.rs_vs_spy_20d_pct.unwrap_or(0.0) >= 0.0)
    {
        let rs_txt = tech
            .rs_vs_spy_20d_pct
            .map(|v| format!(", RS20 {v:+.1}%"))
            .unwrap_or_default();
        (
            "BULLISH",
            format!("Daily/Weekly aligned above EMA50{rs_txt}"),
        )
    } else if !tech.bullish_structure || tech.weekly_trend == MarketTrend::Bearish {
        (
            "BEARISH",
            format!(
                "Weak structure (Weekly {:?}, EMA20 ${:.2} vs EMA50 ${:.2})",
                tech.weekly_trend, tech.ema20, tech.ema50
            ),
        )
    } else {
        (
            "NEUTRAL",
            "Constructive structure but momentum cooling".to_string(),
        )
    };

    // 2. Swing Entry Discipline
    let (entry_stance, entry_reason) =
        if plan.rr_pass && !tech.overextended && tech.rsi14 <= 68.0 {
            (
                "BULLISH",
                format!(
                    "Clean R:R {:.2}:1, EMA20 bias {:+.1}%",
                    plan.risk_reward, tech.bias_ema20_pct
                ),
            )
        } else if tech.overextended
            || plan.risk_reward < 1.2
            || tech.volume_price_signal == "DISTRIBUTION"
        {
            (
                "BEARISH",
                format!(
                    "Poor entry timing (bias {:+.1}%, R:R {:.2}:1, RSI {:.0})",
                    tech.bias_ema20_pct, plan.risk_reward, tech.rsi14
                ),
            )
        } else {
            (
                "NEUTRAL",
                format!("Wait for pullback (R:R {:.2}:1)", plan.risk_reward),
            )
        };

    // 3. Fundamentals & Insider / Wall Street Consensus
    let mut fund_score: i32 = 0;
    let mut fund_notes = Vec::new();
    if let Some(f) = fundamentals {
        if let Some(rev) = f.revenue_growth_yoy_pct {
            if rev >= 10.0 {
                fund_score += 1;
                fund_notes.push(format!("Rev {rev:+.0}%"));
            } else if rev < 0.0 {
                fund_score -= 1;
                fund_notes.push(format!("Rev {rev:+.0}%"));
            }
        }
        if let Some(pe) = f.forward_pe.or(f.trailing_pe) {
            if pe < 0.0 {
                fund_score -= 1;
                fund_notes.push("Neg PE".to_string());
            } else if pe > 60.0 {
                fund_score -= 1;
                fund_notes.push(format!("PE {pe:.0}x"));
            }
        }
    }
    if events.insider_buy_detected {
        fund_score += 1;
        fund_notes.push("Insider Buy".to_string());
    }
    if events.insider_sell_detected {
        fund_score -= 1;
        fund_notes.push("Insider Sell".to_string());
    }
    if let Some(a) = analyst_consensus {
        if a.buy_ratio_pct >= 70.0 {
            fund_score += 1;
            fund_notes.push(format!("Analysts {:.0}% Buy", a.buy_ratio_pct));
        } else if a.buy_ratio_pct < 45.0 {
            fund_score -= 1;
            fund_notes.push(format!("Analysts {:.0}% Buy", a.buy_ratio_pct));
        }
    }
    let (fund_stance, fund_reason) = if fund_score >= 1 {
        (
            "BULLISH",
            if fund_notes.is_empty() {
                "Supportive fundamental & street backdrop".to_string()
            } else {
                fund_notes.join(" · ")
            },
        )
    } else if fund_score <= -1 {
        (
            "BEARISH",
            if fund_notes.is_empty() {
                "Valuation or insider headwinds".to_string()
            } else {
                fund_notes.join(" · ")
            },
        )
    } else {
        (
            "NEUTRAL",
            if fund_notes.is_empty() {
                "Balanced fundamentals / no insider signal".to_string()
            } else {
                fund_notes.join(" · ")
            },
        )
    };

    // 4. Macro & Risk Guardrail
    let sector_bearish = sector.is_some_and(|s| s.etf_trend == MarketTrend::Bearish);
    let options_defensive = options
        .and_then(|o| o.put_call_volume_ratio)
        .is_some_and(|pc| pc >= 1.2);
    let (risk_stance, risk_reason) = if events.earnings_lock
        || regime.trend == MarketTrend::Bearish
        || regime.high_vix
    {
        let mut r = Vec::new();
        if events.earnings_lock {
            r.push("Earnings lock");
        }
        if regime.trend == MarketTrend::Bearish {
            r.push("SPY Bearish");
        }
        if regime.high_vix {
            r.push("High VIX");
        }
        ("BEARISH", r.join(" + "))
    } else if regime.trend == MarketTrend::Bullish
        && !events.macro_alert
        && !sector_bearish
        && !options_defensive
    {
        let sec_txt = sector
            .map(|s| format!(", {} {:?}", s.etf_symbol, s.etf_trend))
            .unwrap_or_default();
        ("BULLISH", format!("SPY Bullish, low VIX{sec_txt}"))
    } else {
        let mut r = Vec::new();
        if events.macro_alert {
            r.push("Macro 48h");
        }
        if sector_bearish {
            r.push("Sector weak");
        }
        if options_defensive {
            r.push("Defensive P/C");
        }
        (
            "NEUTRAL",
            if r.is_empty() {
                format!("Market regime {:?}", regime.trend)
            } else {
                r.join(" · ")
            },
        )
    };

    vec![
        StrategyVote {
            strategy: "Trend Momentum".to_string(),
            stance: trend_stance.to_string(),
            reason: trend_reason,
        },
        StrategyVote {
            strategy: "Swing Entry".to_string(),
            stance: entry_stance.to_string(),
            reason: entry_reason,
        },
        StrategyVote {
            strategy: "Fundamentals".to_string(),
            stance: fund_stance.to_string(),
            reason: fund_reason,
        },
        StrategyVote {
            strategy: "Macro & Risk".to_string(),
            stance: risk_stance.to_string(),
            reason: risk_reason,
        },
    ]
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
            weekly_trend: MarketTrend::Bullish,
            rsi14: 56.0,
            macd_line: 1.2,
            macd_signal: 0.9,
            macd_hist: 0.3,
            macd_bullish: true,
            atr14: 3.5,
            atr_pct: 2.69,
            vwap20: 128.5,
            bias_ema20_pct: 1.56,
            volume_ratio_20: 1.1,
            volume_price_signal: "NEUTRAL".into(),
            rs_vs_spy_20d_pct: Some(2.5),
            rs_vs_spy_60d_pct: Some(5.0),
            rs_vs_qqq_20d_pct: Some(1.5),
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
            macro_events: vec![],
            macro_alert: false,
            recent_sec_filings: vec![],
            filing_alert: false,
            insider_buy_detected: false,
            insider_sell_detected: false,
            recent_news: vec![],
            flags: vec!["EARNINGS_LOCK".into()],
        };

        let (final_action, reasons) =
            apply_risk_override(DecisionAction::Buy, &regime, &tech, &plan, &events, &cfg);
        assert_eq!(final_action, DecisionAction::Avoid);
        assert!(!reasons.is_empty());

        let votes = build_strategy_votes(&regime, &tech, &plan, &events, None, None, None, None);
        assert_eq!(votes.len(), 4);
        assert_eq!(votes[0].stance, "BULLISH");
        assert_eq!(votes[1].stance, "BULLISH");
        assert_eq!(votes[3].stance, "BEARISH");
    }
}
