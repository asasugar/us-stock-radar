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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MarketTrend {
    Bullish,
    Neutral,
    Bearish,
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
    pub recent_sec_filings: Vec<SecFiling>,
    pub filing_alert: bool,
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
    pub rsi14: f64,
    pub atr14: f64,
    pub atr_pct: f64,
    pub vwap20: f64,
    pub bias_ema20_pct: f64,
    pub volume_ratio_20: f64,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DecisionAction {
    Buy,
    WaitPullback,
    SellReduce,
    Avoid,
}

impl DecisionAction {
    pub fn label_zh(self) -> &'static str {
        match self {
            DecisionAction::Buy => "🟢 可分批建仓 (BUY)",
            DecisionAction::WaitPullback => "🟡 等待回踩 / 观望 (WAIT_PULLBACK)",
            DecisionAction::SellReduce => "🔴 减仓 / 止损警戒 (SELL_REDUCE)",
            DecisionAction::Avoid => "⛔ 暂回避 / 禁止追高 (AVOID)",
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
    pub bull_points: Vec<String>,
    pub bear_points: Vec<String>,
    pub llm_used: bool,
    pub llm_model: Option<String>,
    pub data_warnings: Vec<String>,
    pub run_digest: String,
}
