use anyhow::{Result, bail};

use crate::models::{OhlcvBar, TechnicalSnapshot, TradePlan};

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

pub fn analyze_technicals(
    bars: &[OhlcvBar],
    current_price: f64,
    max_bias_ema20_pct: f64,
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
    let rsi14 = compute_rsi14(&closes);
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

    // Deterministic 0..100 technical score
    let mut score: i32 = 50;
    if price > ema20 {
        score += 10;
    } else {
        score -= 8;
    }
    if bullish_structure {
        score += 15;
    } else {
        score -= 15;
    }
    if let Some(e200) = ema200 {
        if price > e200 {
            score += 8;
        } else {
            score -= 8;
        }
    }
    if (42.0..=65.0).contains(&rsi14) {
        score += 10;
    } else if rsi14 > 75.0 || rsi14 < 30.0 {
        score -= 10;
    }
    if price >= vwap20 && bias_ema20_pct <= max_bias_ema20_pct {
        score += 7;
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
        rsi14: round2(rsi14),
        atr14: round2(atr14),
        atr_pct: round2(atr_pct),
        vwap20: round2(vwap20),
        bias_ema20_pct: round2(bias_ema20_pct),
        volume_ratio_20: round2(volume_ratio_20),
        swing_low_10: round2(swing_low_10),
        swing_high_20: round2(swing_high_20),
        bullish_structure,
        overextended,
        technical_score,
    })
}

/// Mechanically compute entry zone, stop-loss, take-profit, and risk/reward ratio.
/// Never delegates exact price arithmetic to the LLM.
pub fn build_trade_plan(
    tech: &TechnicalSnapshot,
    current_price: f64,
    min_risk_reward: f64,
) -> TradePlan {
    let support_anchor = tech.ema20.min(tech.vwap20).max(tech.ema50 * 0.98);
    let entry_ref = if tech.overextended {
        // When overextended, anchor entry near EMA20 pullback instead of chasing spot.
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

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;

    fn synthetic_uptrend_bars(n: usize) -> Vec<OhlcvBar> {
        let start = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        (0..n)
            .map(|i| {
                let base = 100.0 + (i as f64) * 0.6;
                OhlcvBar {
                    date: start + chrono::Duration::days(i as i64),
                    open: base - 0.4,
                    high: base + 1.2,
                    low: base - 1.0,
                    close: base,
                    volume: 1_000_000.0 + (i as f64) * 2_000.0,
                }
            })
            .collect()
    }

    #[test]
    fn uptrend_produces_bullish_structure_and_valid_trade_plan() {
        let bars = synthetic_uptrend_bars(120);
        let spot = bars.last().unwrap().close;
        let tech = analyze_technicals(&bars, spot, 6.0).unwrap();
        assert!(tech.bullish_structure);
        assert!(tech.ema20 > tech.ema50);
        assert!(tech.atr14 > 0.0);

        let plan = build_trade_plan(&tech, spot, 2.0);
        assert!(plan.stop_loss < plan.entry_low);
        assert!(plan.take_profit > plan.entry_high);
        assert!(plan.risk_reward > 0.0);
    }

    #[test]
    fn overextended_price_flags_overextended() {
        let bars = synthetic_uptrend_bars(80);
        let spot = bars.last().unwrap().close * 1.15;
        let tech = analyze_technicals(&bars, spot, 6.0).unwrap();
        assert!(tech.overextended);
        assert!(tech.bias_ema20_pct > 6.0);
    }
}
