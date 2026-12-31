use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OhlcvBar {
    pub date: NaiveDate,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuoteSnapshot {
    pub symbol: String,
    pub price: f64,
    pub prev_close: f64,
    pub change_pct: f64,
    pub pre_market_price: Option<f64>,
    pub post_market_price: Option<f64>,
    pub currency: String,
    pub provider: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MarketTrend {
    Bullish,
    Neutral,
    Bearish,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketRegime {
    pub spy_price: Option<f64>,
    pub spy_ema20: Option<f64>,
    pub spy_ema50: Option<f64>,
    pub qqq_price: Option<f64>,
    pub qqq_ema20: Option<f64>,
    pub vix: Option<f64>,
    pub high_vix: bool,
    pub trend: MarketTrend,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecFiling {
    pub form: String,
    pub filing_date: String,
    pub description: String,
    pub accession_number: String,
    /// Parsed Form 4 transaction direction: "INSIDER_BUY" | "INSIDER_SELL" | "MIXED" | None
    #[serde(default)]
    pub insider_action: Option<String>,
    /// Parsed 8-K item codes with human-readable labels (e.g. "2.02 Results of Operations")
    #[serde(default)]
    pub item_labels: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MacroEvent {
    pub name: String,
    pub date: String,
    pub days_away: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewsItem {
    pub headline: String,
    pub source: String,
    pub published_at: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventGuardrails {
    pub next_earnings_date: Option<String>,
    pub days_to_earnings: Option<i64>,
    pub earnings_lock: bool,
    #[serde(default)]
    pub macro_events: Vec<MacroEvent>,
    #[serde(default)]
    pub macro_alert: bool,
    pub recent_sec_filings: Vec<SecFiling>,
    pub filing_alert: bool,
    #[serde(default)]
    pub insider_buy_detected: bool,
    #[serde(default)]
    pub insider_sell_detected: bool,
    pub recent_news: Vec<NewsItem>,
    pub flags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TechnicalSnapshot {
    pub bars_analyzed: usize,
    pub last_close: f64,
    pub ema20: f64,
    pub ema50: f64,
    pub ema200: Option<f64>,
    #[serde(default)]
    pub weekly_trend: MarketTrend,
    pub rsi14: f64,
    #[serde(default)]
    pub macd_line: f64,
    #[serde(default)]
    pub macd_signal: f64,
    #[serde(default)]
    pub macd_hist: f64,
    #[serde(default)]
    pub macd_bullish: bool,
    pub atr14: f64,
    pub atr_pct: f64,
    pub vwap20: f64,
    pub bias_ema20_pct: f64,
    pub volume_ratio_20: f64,
    /// "BREAKOUT_HIGH_VOL" | "PULLBACK_LOW_VOL" | "DISTRIBUTION_HIGH_VOL" | "NEUTRAL"
    #[serde(default)]
    pub volume_price_signal: String,
    #[serde(default)]
    pub rs_vs_spy_20d_pct: Option<f64>,
    #[serde(default)]
    pub rs_vs_spy_60d_pct: Option<f64>,
    #[serde(default)]
    pub rs_vs_qqq_20d_pct: Option<f64>,
    pub swing_low_10: f64,
    pub swing_high_20: f64,
    pub bullish_structure: bool,
    pub overextended: bool,
    pub technical_score: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradePlan {
    pub entry_low: f64,
    pub entry_high: f64,
    pub stop_loss: f64,
    pub take_profit: f64,
    pub risk_reward: f64,
    pub risk_pct: f64,
    pub reward_pct: f64,
    pub rr_pass: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PositionContext {
    pub avg_cost: f64,
    pub shares: Option<f64>,
    pub unrealized_pnl_pct: f64,
    pub unrealized_pnl_usd: Option<f64>,
    pub trailing_stop: f64,
    pub advice: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptionsSentiment {
    pub expiration: Option<String>,
    pub put_call_volume_ratio: Option<f64>,
    pub put_call_oi_ratio: Option<f64>,
    pub atm_iv_pct: Option<f64>,
    pub implied_move_pct: Option<f64>,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FundamentalsSnapshot {
    pub forward_pe: Option<f64>,
    pub trailing_pe: Option<f64>,
    pub revenue_growth_yoy_pct: Option<f64>,
    pub gross_margin_pct: Option<f64>,
    pub market_cap_b: Option<f64>,
    pub beta: Option<f64>,
    #[serde(default)]
    pub flags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleBacktestStats {
    pub lookback_bars: usize,
    pub horizon_days: usize,
    pub signals_count: usize,
    pub wins: usize,
    pub losses: usize,
    pub win_rate_pct: Option<f64>,
    pub avg_return_pct: Option<f64>,
    pub summary: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DecisionAction {
    Buy,
    WaitPullback,
    SellReduce,
    Avoid,
}

impl DecisionAction {
    pub fn label(self) -> &'static str {
        match self {
            DecisionAction::Buy => "🟢 BUY (Scale In)",
            DecisionAction::WaitPullback => "🟡 WAIT_PULLBACK",
            DecisionAction::SellReduce => "🔴 SELL_REDUCE",
            DecisionAction::Avoid => "⛔ AVOID",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmVerdict {
    pub action: DecisionAction,
    pub confidence: u8,
    pub bull_points: Vec<String>,
    pub bear_points: Vec<String>,
    pub catalyst: String,
    pub invalidation_reason: String,
    pub one_liner: String,
    pub model: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SectorContext {
    pub sector_name: String,
    pub etf_symbol: String,
    pub etf_trend: MarketTrend,
    pub rs_vs_sector_20d_pct: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalystConsensus {
    pub period: String,
    pub strong_buy: i64,
    pub buy: i64,
    pub hold: i64,
    pub sell: i64,
    pub strong_sell: i64,
    pub buy_ratio_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StrategyVote {
    pub strategy: String,
    /// "BULLISH" | "NEUTRAL" | "BEARISH"
    pub stance: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchlistRankItem {
    pub symbol: String,
    pub price: f64,
    pub change_pct: f64,
    pub action: DecisionAction,
    pub technical_score: u8,
    pub risk_reward: f64,
    pub distance_to_entry_pct: f64,
    pub rs_vs_spy_20d_pct: Option<f64>,
    pub weekly_trend: MarketTrend,
    pub one_liner: String,
    pub guardrail_flags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderCallMetric {
    pub provider: String,
    pub ok: bool,
    pub rate_limited: bool,
    pub rl_limit: Option<i64>,
    pub rl_remaining: Option<i64>,
    pub rl_reset_epoch: Option<i64>,
    pub prompt_tokens: Option<i64>,
    pub completion_tokens: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecisionCard {
    pub symbol: String,
    pub generated_at_utc: DateTime<Utc>,
    pub market_time_et: String,
    pub action: DecisionAction,
    pub confidence: u8,
    pub overridden_by_guardrail: bool,
    pub override_reasons: Vec<String>,
    pub one_liner: String,
    pub quote: QuoteSnapshot,
    pub regime: MarketRegime,
    pub technical: TechnicalSnapshot,
    pub trade_plan: TradePlan,
    pub events: EventGuardrails,
    #[serde(default)]
    pub position: Option<PositionContext>,
    #[serde(default)]
    pub options: Option<OptionsSentiment>,
    #[serde(default)]
    pub fundamentals: Option<FundamentalsSnapshot>,
    #[serde(default)]
    pub sector: Option<SectorContext>,
    #[serde(default)]
    pub analyst_consensus: Option<AnalystConsensus>,
    #[serde(default)]
    pub strategy_votes: Vec<StrategyVote>,
    #[serde(default)]
    pub backtest: Option<RuleBacktestStats>,
    pub bull_points: Vec<String>,
    pub bear_points: Vec<String>,
    pub llm_used: bool,
    pub llm_model: Option<String>,
    #[serde(default)]
    pub api_calls: Vec<ProviderCallMetric>,
    pub data_warnings: Vec<String>,
    pub run_digest: String,
}
