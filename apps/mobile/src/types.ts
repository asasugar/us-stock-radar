export type DecisionAction = 'BUY' | 'WAIT_PULLBACK' | 'SELL_REDUCE' | 'AVOID';

export interface OhlcvBar {
  date: string;
  open: number;
  high: number;
  low: number;
  close: number;
  volume: number;
}

export interface WatchlistItem {
  symbol: string;
  note: string;
  avg_cost?: number | null;
  shares?: number | null;
  created_at: string;
}

export interface PositionContext {
  avg_cost: number;
  shares?: number | null;
  unrealized_pnl_pct: number;
  unrealized_pnl_usd?: number | null;
  trailing_stop: number;
  advice: string;
}

export interface OptionsSentiment {
  expiration?: string | null;
  put_call_volume_ratio?: number | null;
  put_call_oi_ratio?: number | null;
  atm_iv_pct?: number | null;
  implied_move_pct?: number | null;
  label: string;
}

export interface FundamentalsSnapshot {
  forward_pe?: number | null;
  trailing_pe?: number | null;
  revenue_growth_yoy_pct?: number | null;
  gross_margin_pct?: number | null;
  market_cap_b?: number | null;
  beta?: number | null;
  flags: string[];
}

export interface RuleBacktestStats {
  lookback_bars: number;
  horizon_days: number;
  signals_count: number;
  wins: number;
  losses: number;
  win_rate_pct?: number | null;
  avg_return_pct?: number | null;
  summary: string;
}

export interface SectorContext {
  sector_name: string;
  etf_symbol: string;
  etf_trend: string;
  rs_vs_sector_20d_pct?: number | null;
}

export interface AnalystConsensus {
  period: string;
  strong_buy: number;
  buy: number;
  hold: number;
  sell: number;
  strong_sell: number;
  buy_ratio_pct: number;
}

export interface StrategyVote {
  strategy: string;
  stance: 'BULLISH' | 'NEUTRAL' | 'BEARISH' | string;
  reason: string;
}

export interface WatchlistRankItem {
  symbol: string;
  price: number;
  change_pct: number;
  action: DecisionAction;
  technical_score: number;
  risk_reward: number;
  distance_to_entry_pct: number;
  rs_vs_spy_20d_pct?: number | null;
  weekly_trend: string;
  one_liner: string;
  guardrail_flags: string[];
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
    weekly_trend?: string;
    rsi14: number;
    macd_hist?: number;
    macd_bullish?: boolean;
    atr14: number;
    bias_ema20_pct: number;
    volume_price_signal?: string;
    rs_vs_spy_20d_pct?: number | null;
    rs_vs_spy_60d_pct?: number | null;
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
    days_to_earnings?: number | null;
    recent_news: Array<{ headline: string; source: string; published_at: string; url?: string }>;
    recent_sec_filings: Array<{ form: string; filing_date: string; description: string }>;
  };
  bull_points: string[];
  bear_points: string[];
  position?: PositionContext | null;
  options?: OptionsSentiment | null;
  fundamentals?: FundamentalsSnapshot | null;
  sector?: SectorContext | null;
  analyst_consensus?: AnalystConsensus | null;
  strategy_votes?: StrategyVote[];
  backtest?: RuleBacktestStats | null;
  llm_model?: string | null;
  data_warnings?: string[];
  run_digest: string;
}

export interface DecisionRecord {
  id: number;
  symbol: string;
  action: DecisionAction;
  confidence: number;
  spot_price: number;
  entry_low: number;
  entry_high: number;
  stop_loss: number;
  take_profit: number;
  risk_reward: number;
  one_liner: string;
  run_digest: string;
  created_at: string;
  outcome_status?: string | null;
  outcome_return_pct?: number | null;
  card: DecisionCard;
}

export interface OutcomeSummary {
  evaluated_count: number;
  hit_target: number;
  hit_stop: number;
  open_count: number;
  win_rate_pct?: number | null;
}

export interface ConfigStatus {
  market_time_et: string;
  auth_enabled: boolean;
  llm_enabled: boolean;
  finnhub_enabled: boolean;
  telegram_enabled: boolean;
  discord_enabled: boolean;
  schedule_et_times: string[];
  intraday_poll_minutes: number;
}

export interface SettingFieldView {
  key: string;
  is_secret: boolean;
  is_set: boolean;
  value?: string | null;
  masked?: string | null;
  source: 'db' | 'env' | 'default' | string;
}

export interface ProviderUsageSummary {
  provider: string;
  today_calls: number;
  month_calls: number;
  today_errors: number;
  today_rate_limited: number;
  rl_limit?: number | null;
  rl_remaining?: number | null;
  rl_reset_epoch?: number | null;
  today_tokens: number;
  month_tokens: number;
  last_called_at?: string | null;
}
