export type DecisionAction = 'BUY' | 'WAIT_PULLBACK' | 'SELL_REDUCE' | 'AVOID';

export interface OhlcvBar {
  date: string;
  open: number;
  high: number;
  low: number;
  close: number;
  volume: number;
}

export interface DecisionCard {
  symbol: string;
  market_time_et: string;
  action: DecisionAction;
  confidence: number;
  overridden_by_guardrail: boolean;
  override_reasons: string[];
  one_liner: string;
  quote: {
    symbol: string;
    price: number;
    change_pct: number;
    pre_market_price?: number | null;
    post_market_price?: number | null;
  };
  regime: {
    summary: string;
    high_vix: boolean;
    trend: string;
  };
  technical: {
    ema20: number;
    ema50: number;
    rsi14: number;
    atr14: number;
    bias_ema20_pct: number;
    technical_score: number;
  };
  trade_plan: {
    entry_low: number;
    entry_high: number;
    stop_loss: number;
    take_profit: number;
    risk_reward: number;
    risk_pct: number;
    reward_pct: number;
    rr_pass: boolean;
  };
  events: {
    flags: string[];
    next_earnings_date?: string | null;
    recent_news: Array<{ headline: string; source: string; published_at: string }>;
    recent_sec_filings: Array<{ form: string; filing_date: string; description: string }>;
  };
  bull_points: string[];
  bear_points: string[];
  llm_model?: string | null;
  run_digest: string;
}
