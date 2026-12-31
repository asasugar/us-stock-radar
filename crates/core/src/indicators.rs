use anyhow::{Result, bail};
use chrono::Datelike;

use crate::models::{
    MarketTrend, OhlcvBar, PositionContext, RuleBacktestStats, TechnicalSnapshot, TradePlan,
};

fn round2(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    (v * 100.0).round() / 100.0
}

pub fn compute_ema_series(values: &[f64], period: usize) -> Option<Vec<f64>> {
    if period == 0 || values.len() < period {
        return None;
    }
    let k = 2.0 / (period as f64 + 1.0);
    let seed: f64 = values[..period].iter().sum::<f64>() / period as f64;
    let mut out = Vec::with_capacity(values.len());
    for _ in 0..(period - 1) {
        out.push(f64::NAN);
    }
    out.push(seed);
    let mut prev = seed;
    for &v in &values[period..] {
        let next = (v - prev) * k + prev;
        out.push(next);
        prev = next;
    }
    Some(out)
}

pub fn compute_last_ema(values: &[f64], period: usize) -> Option<f64> {
    compute_ema_series(values, period)
        .and_then(|s| s.last().copied())
        .filter(|v| v.is_finite())
}

pub fn compute_macd(closes: &[f64]) -> (f64, f64, f64, bool) {
    let (Some(ema12), Some(ema26)) = (
        compute_ema_series(closes, 12),
        compute_ema_series(closes, 26),
    ) else {
        return (0.0, 0.0, 0.0, false);
    };

    let macd_vals: Vec<f64> = ema12
        .iter()
        .zip(ema26.iter())
        .filter_map(|(&a, &b)| {
            if a.is_finite() && b.is_finite() {
                Some(a - b)
            } else {
                None
            }
        })
        .collect();

    if macd_vals.len() < 9 {
        return (0.0, 0.0, 0.0, false);
    }

    let signal_series = compute_ema_series(&macd_vals, 9).unwrap_or_default();
    let macd_line = *macd_vals.last().unwrap_or(&0.0);
    let signal = signal_series
        .last()
        .copied()
        .filter(|v| v.is_finite())
        .unwrap_or(0.0);
    let hist = macd_line - signal;
    let prev_hist = if macd_vals.len() >= 2 && signal_series.len() >= 2 {
        let pm = macd_vals[macd_vals.len() - 2];
        let ps = signal_series[signal_series.len() - 2];
        if ps.is_finite() { pm - ps } else { hist }
    } else {
        hist
    };
    let bullish = hist > 0.0 || (hist > prev_hist && macd_line >= signal * 0.98);
    (round2(macd_line), round2(signal), round2(hist), bullish)
}

/// Resample daily bars into ISO-week bars and determine weekly EMA10 vs EMA20 trend.
pub fn compute_weekly_trend(bars: &[OhlcvBar]) -> MarketTrend {
    let mut weekly_closes: Vec<f64> = Vec::new();
    let mut cur_key: Option<(i32, u32)> = None;
    let mut cur_close = 0.0;

    for b in bars {
        let iso = b.date.iso_week();
        let key = (iso.year(), iso.week());
        if cur_key != Some(key) {
            if cur_key.is_some() {
                weekly_closes.push(cur_close);
            }
            cur_key = Some(key);
        }
        cur_close = b.close;
    }
    if cur_key.is_some() {
        weekly_closes.push(cur_close);
    }

    if weekly_closes.len() < 22 {
        return MarketTrend::Unknown;
    }
    let last = *weekly_closes.last().unwrap();
    let e10 = compute_last_ema(&weekly_closes, 10).unwrap_or(last);
    let e20 = compute_last_ema(&weekly_closes, 20).unwrap_or(last);

    if last > e10 && e10 >= e20 {
        MarketTrend::Bullish
    } else if last < e10 && last < e20 {
        MarketTrend::Bearish
    } else {
        MarketTrend::Neutral
    }
}

pub fn compute_return_over_bars(bars: &[OhlcvBar], lookback: usize) -> Option<f64> {
    if bars.len() <= lookback {
        return None;
    }
    let start = bars[bars.len() - 1 - lookback].close;
    let end = bars.last()?.close;
    if start <= 0.0 || !start.is_finite() || !end.is_finite() {
        return None;
    }
    Some(((end - start) / start) * 100.0)
}

pub fn compute_relative_strength(
    stock_bars: &[OhlcvBar],
    bench_bars: &[OhlcvBar],
    lookback: usize,
) -> Option<f64> {
    let stock_ret = compute_return_over_bars(stock_bars, lookback)?;
    let bench_ret = compute_return_over_bars(bench_bars, lookback)?;
    Some(round2(stock_ret - bench_ret))
}

pub fn compute_rsi14(closes: &[f64]) -> f64 {
    let period = 14usize;
    if closes.len() <= period {
        return 50.0;
    }
    let mut gain_sum = 0.0;
    let mut loss_sum = 0.0;
    for i in 1..=period {
        let diff = closes[i] - closes[i - 1];
        if diff >= 0.0 {
            gain_sum += diff;
        } else {
            loss_sum += -diff;
        }
    }
    let mut avg_gain = gain_sum / period as f64;
    let mut avg_loss = loss_sum / period as f64;
    for i in (period + 1)..closes.len() {
        let diff = closes[i] - closes[i - 1];
        let gain = diff.max(0.0);
        let loss = (-diff).max(0.0);
        avg_gain = (avg_gain * (period as f64 - 1.0) + gain) / period as f64;
        avg_loss = (avg_loss * (period as f64 - 1.0) + loss) / period as f64;
    }
    if avg_loss <= 1e-12 {
        return 100.0;
    }
    let rs = avg_gain / avg_loss;
    100.0 - (100.0 / (1.0 + rs))
}

pub fn compute_atr14(bars: &[OhlcvBar]) -> f64 {
    let period = 14usize;
    if bars.len() <= period {
        return bars
            .last()
            .map(|b| (b.high - b.low).max(0.01))
            .unwrap_or(0.01);
    }
    let mut trs = Vec::with_capacity(bars.len() - 1);
    for i in 1..bars.len() {
        let cur = &bars[i];
        let prev_close = bars[i - 1].close;
        let tr = (cur.high - cur.low)
            .max((cur.high - prev_close).abs())
            .max((cur.low - prev_close).abs());
        trs.push(tr);
    }
    let mut atr: f64 = trs[..period].iter().sum::<f64>() / period as f64;
    for &tr in &trs[period..] {
        atr = (atr * (period as f64 - 1.0) + tr) / period as f64;
    }
    atr.max(0.01)
}

pub fn compute_vwap(bars: &[OhlcvBar], window: usize) -> f64 {
    let slice = if bars.len() > window {
        &bars[bars.len() - window..]
    } else {
        bars
    };
    let mut pv = 0.0;
    let mut vol = 0.0;
    for b in slice {
        let typical = (b.high + b.low + b.close) / 3.0;
        let v = b.volume.max(0.0);
        pv += typical * v;
        vol += v;
    }
    if vol <= 1e-9 {
        return slice.last().map(|b| b.close).unwrap_or(0.0);
    }
    pv / vol
}

fn classify_volume_price(bars: &[OhlcvBar], volume_ratio_20: f64) -> String {
    if bars.len() < 2 {
        return "NEUTRAL".to_string();
    }
    let last = bars.last().unwrap();
    let prev = &bars[bars.len() - 2];
    let day_ret = if prev.close > 0.0 {
        ((last.close - prev.close) / prev.close) * 100.0
    } else {
        0.0
    };
    if volume_ratio_20 >= 1.35 && day_ret >= 1.0 {
        "BREAKOUT_HIGH_VOL".to_string()
    } else if volume_ratio_20 >= 1.35 && day_ret <= -1.0 {
        "DISTRIBUTION_HIGH_VOL".to_string()
    } else if volume_ratio_20 <= 0.85 && day_ret < 0.0 && day_ret > -2.5 {
        "PULLBACK_LOW_VOL".to_string()
    } else {
        "NEUTRAL".to_string()
    }
}

pub fn analyze_technicals(
    bars: &[OhlcvBar],
    current_price: f64,
    max_bias_ema20_pct: f64,
    spy_bars: Option<&[OhlcvBar]>,
    qqq_bars: Option<&[OhlcvBar]>,
) -> Result<TechnicalSnapshot> {
    if bars.len() < 55 {
        bail!(
            "insufficient daily bars for US technical analysis: got {}, need >= 55",
            bars.len()
        );
    }

    let closes: Vec<f64> = bars.iter().map(|b| b.close).collect();
    let last_bar = bars.last().unwrap();
    let price = if current_price > 0.0 && current_price.is_finite() {
        current_price
    } else {
        last_bar.close
    };

    let ema20 = compute_last_ema(&closes, 20).unwrap_or(price);
    let ema50 = compute_last_ema(&closes, 50).unwrap_or(price);
    let ema200 = compute_last_ema(&closes, 200);
    let weekly_trend = compute_weekly_trend(bars);
    let rsi14 = compute_rsi14(&closes);
    let (macd_line, macd_signal, macd_hist, macd_bullish) = compute_macd(&closes);
    let atr14 = compute_atr14(bars);
    let atr_pct = if price > 0.0 {
        (atr14 / price) * 100.0
    } else {
        0.0
    };
    let vwap20 = compute_vwap(bars, 20);
    let bias_ema20_pct = if ema20 > 0.0 {
        ((price - ema20) / ema20) * 100.0
    } else {
        0.0
    };

    let vol_window = &bars[bars.len().saturating_sub(21)..bars.len() - 1];
    let avg_vol20 = if vol_window.is_empty() {
        last_bar.volume.max(1.0)
    } else {
        (vol_window.iter().map(|b| b.volume).sum::<f64>() / vol_window.len() as f64).max(1.0)
    };
    let volume_ratio_20 = last_bar.volume / avg_vol20;
    let volume_price_signal = classify_volume_price(bars, volume_ratio_20);

    let rs_vs_spy_20d_pct = spy_bars.and_then(|b| compute_relative_strength(bars, b, 20));
    let rs_vs_spy_60d_pct = spy_bars.and_then(|b| compute_relative_strength(bars, b, 60));
    let rs_vs_qqq_20d_pct = qqq_bars.and_then(|b| compute_relative_strength(bars, b, 20));

    let swing_low_10 = bars[bars.len().saturating_sub(10)..]
        .iter()
        .map(|b| b.low)
        .fold(f64::INFINITY, f64::min);
    let swing_high_20 = bars[bars.len().saturating_sub(20)..]
        .iter()
        .map(|b| b.high)
        .fold(f64::NEG_INFINITY, f64::max);

    let bullish_structure = price > ema50 && ema20 >= ema50;
    let overextended = bias_ema20_pct > max_bias_ema20_pct || rsi14 > 75.0;

    // Deterministic 0..100 technical score combining daily, weekly, MACD, volume-price & RS
    let mut score: i32 = 50;
    if price > ema20 {
        score += 8;
    } else {
        score -= 7;
    }
    if bullish_structure {
        score += 12;
    } else {
        score -= 12;
    }
    match weekly_trend {
        MarketTrend::Bullish => score += 8,
        MarketTrend::Bearish => score -= 10,
        _ => {}
    }
    if let Some(e200) = ema200 {
        if price > e200 {
            score += 6;
        } else {
            score -= 6;
        }
    }
    if macd_bullish {
        score += 6;
    } else {
        score -= 5;
    }
    if (42.0..=65.0).contains(&rsi14) {
        score += 8;
    } else if rsi14 > 75.0 || rsi14 < 30.0 {
        score -= 8;
    }
    match volume_price_signal.as_str() {
        "BREAKOUT_HIGH_VOL" | "PULLBACK_LOW_VOL" => score += 6,
        "DISTRIBUTION_HIGH_VOL" => score -= 10,
        _ => {}
    }
    if let Some(rs20) = rs_vs_spy_20d_pct {
        if rs20 >= 3.0 {
            score += 7;
        } else if rs20 <= -5.0 {
            score -= 8;
        }
    }
    if price >= vwap20 && bias_ema20_pct <= max_bias_ema20_pct {
        score += 4;
    }
    if overextended {
        score -= 12;
    }
    let technical_score = score.clamp(0, 100) as u8;

    Ok(TechnicalSnapshot {
        bars_analyzed: bars.len(),
        last_close: round2(last_bar.close),
        ema20: round2(ema20),
        ema50: round2(ema50),
        ema200: ema200.map(round2),
        weekly_trend,
        rsi14: round2(rsi14),
        macd_line,
        macd_signal,
        macd_hist,
        macd_bullish,
        atr14: round2(atr14),
        atr_pct: round2(atr_pct),
        vwap20: round2(vwap20),
        bias_ema20_pct: round2(bias_ema20_pct),
        volume_ratio_20: round2(volume_ratio_20),
        volume_price_signal,
        rs_vs_spy_20d_pct,
        rs_vs_spy_60d_pct,
        rs_vs_qqq_20d_pct,
        swing_low_10: round2(swing_low_10),
        swing_high_20: round2(swing_high_20),
        bullish_structure,
        overextended,
        technical_score,
    })
}

/// Mechanically compute entry zone, stop-loss, take-profit, and risk/reward ratio.
pub fn build_trade_plan(
    tech: &TechnicalSnapshot,
    current_price: f64,
    min_risk_reward: f64,
) -> TradePlan {
    let support_anchor = tech.ema20.min(tech.vwap20).max(tech.ema50 * 0.98);
    let entry_ref = if tech.overextended {
        tech.ema20
    } else {
        current_price.min(tech.ema20 * 1.02)
    };

    let entry_low = (support_anchor.min(entry_ref) - 0.25 * tech.atr14).max(0.01);
    let entry_high = (entry_ref + 0.25 * tech.atr14).max(entry_low + 0.01);
    let entry_mid = (entry_low + entry_high) / 2.0;

    let atr_stop = entry_mid - 1.5 * tech.atr14;
    let stop_loss = tech.swing_low_10.min(atr_stop).max(0.01);
    let risk = (entry_mid - stop_loss).max(0.01);

    let atr_target = entry_mid + 2.5 * tech.atr14;
    let take_profit = tech.swing_high_20.max(atr_target);
    let reward = (take_profit - entry_mid).max(0.0);

    let risk_reward = reward / risk;
    let risk_pct = (risk / entry_mid) * 100.0;
    let reward_pct = (reward / entry_mid) * 100.0;

    TradePlan {
        entry_low: round2(entry_low),
        entry_high: round2(entry_high),
        stop_loss: round2(stop_loss),
        take_profit: round2(take_profit),
        risk_reward: round2(risk_reward),
        risk_pct: round2(risk_pct),
        reward_pct: round2(reward_pct),
        rr_pass: risk_reward >= min_risk_reward,
    }
}

/// Build position-aware guidance (trailing stop, take-profit trim, or stop defense).
pub fn build_position_context(
    avg_cost: f64,
    shares: Option<f64>,
    spot_price: f64,
    tech: &TechnicalSnapshot,
    plan: &TradePlan,
) -> PositionContext {
    let pnl_pct = if avg_cost > 0.0 {
        ((spot_price - avg_cost) / avg_cost) * 100.0
    } else {
        0.0
    };
    let pnl_usd = shares.map(|s| round2((spot_price - avg_cost) * s));

    // Dynamic trailing stop: raise stop to breakeven+ when up >= 8%, else max(swing_low_10, spot - 1.5*ATR)
    let raw_trailing = (spot_price - 1.5 * tech.atr14).max(tech.swing_low_10);
    let trailing_stop = if pnl_pct >= 8.0 {
        raw_trailing.max(avg_cost * 1.01)
    } else {
        raw_trailing.max(plan.stop_loss)
    };

    let advice = if spot_price <= plan.stop_loss || (!tech.bullish_structure && pnl_pct < -5.0) {
        format!(
            "Position underwater ({:+.1}%) and structure weakened — trim or cut below ${:.2}.",
            pnl_pct, plan.stop_loss
        )
    } else if pnl_pct >= 15.0 && tech.overextended {
        format!(
            "Strong profit ({:+.1}%) with overextended bias — scale out 30-50% and trail stop at ${:.2}.",
            pnl_pct, trailing_stop
        )
    } else if pnl_pct >= 8.0 {
        format!(
            "In profit ({:+.1}%) — hold winner and protect gains with trailing stop at ${:.2}.",
            pnl_pct, trailing_stop
        )
    } else {
        format!(
            "Position near cost ({:+.1}%) — hold while above ${:.2}; target ${:.2}.",
            pnl_pct, trailing_stop, plan.take_profit
        )
    };

    PositionContext {
        avg_cost: round2(avg_cost),
        shares,
        unrealized_pnl_pct: round2(pnl_pct),
        unrealized_pnl_usd: pnl_usd,
        trailing_stop: round2(trailing_stop),
        advice,
    }
}

/// Fast pure-Rust historical rule backtest over available daily bars (< 2ms).
/// Simulates Layer 2 BUY setups and checks whether target or stop is hit first within `horizon_days`.
pub fn run_rule_backtest(
    bars: &[OhlcvBar],
    max_bias_ema20_pct: f64,
    min_risk_reward: f64,
    horizon_days: usize,
) -> Option<RuleBacktestStats> {
    if bars.len() < 90 + horizon_days {
        return None;
    }

    let mut signals = 0usize;
    let mut wins = 0usize;
    let mut losses = 0usize;
    let mut returns: Vec<f64> = Vec::new();
    let mut next_allowed_idx = 60usize;

    for i in 60..(bars.len() - horizon_days) {
        if i < next_allowed_idx {
            continue;
        }
        let slice = &bars[..=i];
        let spot = bars[i].close;
        let Ok(tech) = analyze_technicals(slice, spot, max_bias_ema20_pct, None, None) else {
            continue;
        };
        let plan = build_trade_plan(&tech, spot, min_risk_reward);

        if !(tech.bullish_structure && !tech.overextended && plan.rr_pass && tech.macd_bullish) {
            continue;
        }

        signals += 1;
        let mut resolved = false;
        let mut exit_ret = 0.0;
        for j in (i + 1)..=(i + horizon_days) {
            let b = &bars[j];
            if b.low <= plan.stop_loss {
                losses += 1;
                exit_ret = ((plan.stop_loss - spot) / spot) * 100.0;
                resolved = true;
                next_allowed_idx = j + 3;
                break;
            }
            if b.high >= plan.take_profit {
                wins += 1;
                exit_ret = ((plan.take_profit - spot) / spot) * 100.0;
                resolved = true;
                next_allowed_idx = j + 3;
                break;
            }
        }
        if !resolved {
            let end_close = bars[i + horizon_days].close;
            exit_ret = ((end_close - spot) / spot) * 100.0;
            if exit_ret > 0.0 {
                wins += 1;
            } else {
                losses += 1;
            }
            next_allowed_idx = i + horizon_days + 1;
        }
        returns.push(exit_ret);
    }

    let win_rate_pct = if signals > 0 {
        Some(round2((wins as f64 / signals as f64) * 100.0))
    } else {
        None
    };
    let avg_return_pct = if !returns.is_empty() {
        Some(round2(
            returns.iter().sum::<f64>() / returns.len() as f64,
        ))
    } else {
        None
    };

    let summary = if signals == 0 {
        format!(
            "0 qualifying BUY setups over {} daily bars ({}d horizon).",
            bars.len(),
            horizon_days
        )
    } else {
        format!(
            "{} setups over {} bars ({}d): {}/{} wins ({:.1}%), avg {:+.2}%.",
            signals,
            bars.len(),
            horizon_days,
            wins,
            signals,
            win_rate_pct.unwrap_or(0.0),
            avg_return_pct.unwrap_or(0.0)
        )
    };

    Some(RuleBacktestStats {
        lookback_bars: bars.len(),
        horizon_days,
        signals_count: signals,
        wins,
        losses,
        win_rate_pct,
        avg_return_pct,
        summary,
    })
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;

    fn synthetic_uptrend_bars(n: usize) -> Vec<OhlcvBar> {
        let start = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
        (0..n)
            .map(|i| {
                let base = 100.0 + (i as f64) * 0.45 + ((i % 7) as f64 - 3.0) * 0.4;
                OhlcvBar {
                    date: start + chrono::Duration::days(i as i64),
                    open: base - 0.4,
                    high: base + 1.5,
                    low: base - 1.1,
                    close: base,
                    volume: 1_000_000.0 + (i as f64) * 2_000.0,
                }
            })
            .collect()
    }

    #[test]
    fn uptrend_produces_bullish_structure_weekly_trend_and_backtest() {
        let bars = synthetic_uptrend_bars(220);
        let spot = bars.last().unwrap().close;
        let tech = analyze_technicals(&bars, spot, 6.0, Some(&bars), None).unwrap();
        assert!(tech.bullish_structure);
        assert_eq!(tech.weekly_trend, MarketTrend::Bullish);
        assert_eq!(tech.rs_vs_spy_20d_pct, Some(0.0));

        let plan = build_trade_plan(&tech, spot, 2.0);
        assert!(plan.stop_loss < plan.entry_low);
        assert!(plan.take_profit > plan.entry_high);

        let bt = run_rule_backtest(&bars, 6.0, 1.5, 15).unwrap();
        assert!(bt.signals_count > 0);
    }

    #[test]
    fn overextended_price_flags_overextended() {
        let bars = synthetic_uptrend_bars(100);
        let spot = bars.last().unwrap().close * 1.15;
        let tech = analyze_technicals(&bars, spot, 6.0, None, None).unwrap();
        assert!(tech.overextended);
        assert!(tech.bias_ema20_pct > 6.0);
    }

    #[test]
    fn position_context_raises_trailing_stop_in_profit() {
        let bars = synthetic_uptrend_bars(120);
        let spot = bars.last().unwrap().close;
        let tech = analyze_technicals(&bars, spot, 6.0, None, None).unwrap();
        let plan = build_trade_plan(&tech, spot, 2.0);
        let pos = build_position_context(spot * 0.85, Some(50.0), spot, &tech, &plan);
        assert!(pos.unrealized_pnl_pct > 15.0);
        assert!(pos.trailing_stop >= pos.avg_cost * 1.01);
    }
}
