use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use reqwest::Client;
use serde::Deserialize;

use crate::indicators::compute_last_ema;
use crate::models::{MarketRegime, MarketTrend, OhlcvBar, QuoteSnapshot};

#[derive(Debug, Deserialize)]
struct YahooChartResponse {
    chart: YahooChartBody,
}

#[derive(Debug, Deserialize)]
struct YahooChartBody {
    result: Option<Vec<YahooChartResult>>,
    error: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct YahooChartResult {
    meta: YahooChartMeta,
    timestamp: Option<Vec<i64>>,
    indicators: YahooIndicators,
}

#[derive(Debug, Deserialize)]
struct YahooChartMeta {
    symbol: Option<String>,
    currency: Option<String>,
    #[serde(rename = "regularMarketPrice")]
    regular_market_price: Option<f64>,
    #[serde(rename = "chartPreviousClose")]
    chart_previous_close: Option<f64>,
    #[serde(rename = "previousClose")]
    previous_close: Option<f64>,
    #[serde(rename = "preMarketPrice")]
    pre_market_price: Option<f64>,
    #[serde(rename = "postMarketPrice")]
    post_market_price: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct YahooIndicators {
    quote: Vec<YahooQuoteSeries>,
}

#[derive(Debug, Deserialize)]
struct YahooQuoteSeries {
    open: Option<Vec<Option<f64>>>,
    high: Option<Vec<Option<f64>>>,
    low: Option<Vec<Option<f64>>>,
    close: Option<Vec<Option<f64>>>,
    volume: Option<Vec<Option<f64>>>,
}

pub async fn fetch_us_daily_bars(
    client: &Client,
    symbol: &str,
    range: &str,
) -> Result<(QuoteSnapshot, Vec<OhlcvBar>)> {
    let clean = symbol.trim().to_uppercase();
    let url = format!(
        "https://query1.finance.yahoo.com/v8/finance/chart/{}?interval=1d&range={}&includePrePost=true",
        clean, range
    );

    let resp = client
        .get(&url)
        .header("User-Agent", "Mozilla/5.0 (compatible; us-stock-radar/0.1)")
        .send()
        .await
        .with_context(|| format!("failed to request Yahoo Finance for {clean}"))?;

    if !resp.status().is_success() {
        bail!(
            "Yahoo Finance returned HTTP {} for {}",
            resp.status(),
            clean
        );
    }

    let body: YahooChartResponse = resp
        .json()
        .await
        .with_context(|| format!("failed to parse Yahoo Finance JSON for {clean}"))?;

    if let Some(err) = body.chart.error {
        bail!("Yahoo Finance error for {clean}: {err}");
    }

    let result = body
        .chart
        .result
        .and_then(|mut v| v.pop())
        .with_context(|| format!("empty Yahoo Finance result for {clean}"))?;

    let timestamps = result.timestamp.unwrap_or_default();
    let quote_series = result
        .indicators
        .quote
        .into_iter()
        .next()
        .with_context(|| format!("missing quote series for {clean}"))?;

    let opens = quote_series.open.unwrap_or_default();
    let highs = quote_series.high.unwrap_or_default();
    let lows = quote_series.low.unwrap_or_default();
    let closes = quote_series.close.unwrap_or_default();
    let volumes = quote_series.volume.unwrap_or_default();

    let mut bars = Vec::with_capacity(timestamps.len());
    for i in 0..timestamps.len() {
        let (Some(o), Some(h), Some(l), Some(c)) = (
            opens.get(i).and_then(|v| *v),
            highs.get(i).and_then(|v| *v),
            lows.get(i).and_then(|v| *v),
            closes.get(i).and_then(|v| *v),
        ) else {
            continue;
        };
        if !(o.is_finite() && h.is_finite() && l.is_finite() && c.is_finite() && c > 0.0) {
            continue;
        }
        let vol = volumes.get(i).and_then(|v| *v).unwrap_or(0.0);
        let Some(dt) = DateTime::<Utc>::from_timestamp(timestamps[i], 0) else {
            continue;
        };
        bars.push(OhlcvBar {
            date: dt.date_naive(),
            open: o,
            high: h,
            low: l,
            close: c,
            volume: if vol.is_finite() { vol } else { 0.0 },
        });
    }

    if bars.is_empty() {
        bail!("no valid OHLCV bars returned for {clean}");
    }

    let last_close = bars.last().unwrap().close;
    let price = result.meta.regular_market_price.unwrap_or(last_close);
    // Yahoo Finance `chartPreviousClose` reflects the start of the requested range (e.g. 1y ago),
    // not the previous trading day. Prefer `previousClose`, then the penultimate daily bar.
    let prev_close = result
        .meta
        .previous_close
        .or_else(|| bars.get(bars.len().saturating_sub(2)).map(|b| b.close))
        .or(result.meta.chart_previous_close)
        .unwrap_or(last_close);
    let change_pct = if prev_close > 0.0 {
        ((price - prev_close) / prev_close) * 100.0
    } else {
        0.0
    };

    let quote = QuoteSnapshot {
        symbol: result.meta.symbol.unwrap_or(clean),
        price: (price * 100.0).round() / 100.0,
        prev_close: (prev_close * 100.0).round() / 100.0,
        change_pct: (change_pct * 100.0).round() / 100.0,
        pre_market_price: result.meta.pre_market_price,
        post_market_price: result.meta.post_market_price,
        currency: result.meta.currency.unwrap_or_else(|| "USD".to_string()),
        provider: "yahoo_finance".to_string(),
    };

    Ok((quote, bars))
}

/// Layer 1 market regime check using SPY, QQQ, and ^VIX (fail-open per symbol).
pub async fn fetch_us_market_regime(
    client: &Client,
    high_vix_threshold: f64,
    warnings: &mut Vec<String>,
) -> MarketRegime {
    let (spy_res, qqq_res, vix_res) = tokio::join!(
        fetch_us_daily_bars(client, "SPY", "6mo"),
        fetch_us_daily_bars(client, "QQQ", "6mo"),
        fetch_us_daily_bars(client, "^VIX", "1mo"),
    );

    let (spy_price, spy_ema20, spy_ema50) = match spy_res {
        Ok((q, bars)) => {
            let closes: Vec<f64> = bars.iter().map(|b| b.close).collect();
            (
                Some(q.price),
                compute_last_ema(&closes, 20).map(|v| (v * 100.0).round() / 100.0),
                compute_last_ema(&closes, 50).map(|v| (v * 100.0).round() / 100.0),
            )
        }
        Err(e) => {
            warnings.push(format!("SPY regime unavailable: {e}"));
            (None, None, None)
        }
    };

    let (qqq_price, qqq_ema20) = match qqq_res {
        Ok((q, bars)) => {
            let closes: Vec<f64> = bars.iter().map(|b| b.close).collect();
            (
                Some(q.price),
                compute_last_ema(&closes, 20).map(|v| (v * 100.0).round() / 100.0),
            )
        }
        Err(e) => {
            warnings.push(format!("QQQ regime unavailable: {e}"));
            (None, None)
        }
    };

    let vix = match vix_res {
        Ok((q, _)) => Some(q.price),
        Err(e) => {
            warnings.push(format!("VIX unavailable: {e}"));
            None
        }
    };

    let high_vix = vix.is_some_and(|v| v >= high_vix_threshold);

    let trend = match (spy_price, spy_ema20, spy_ema50) {
        (Some(p), Some(e20), Some(e50)) if p > e20 && e20 >= e50 => MarketTrend::Bullish,
        (Some(p), Some(e20), Some(e50)) if p < e20 && p < e50 => MarketTrend::Bearish,
        (Some(_), Some(_), Some(_)) => MarketTrend::Neutral,
        _ => MarketTrend::Unknown,
    };

    let summary = format!(
        "SPY={} (EMA20={}, EMA50={}) | QQQ={} | VIX={} -> {:?}",
        spy_price.map_or("N/A".into(), |v| format!("{v:.2}")),
        spy_ema20.map_or("N/A".into(), |v| format!("{v:.2}")),
        spy_ema50.map_or("N/A".into(), |v| format!("{v:.2}")),
        qqq_price.map_or("N/A".into(), |v| format!("{v:.2}")),
        vix.map_or("N/A".into(), |v| format!("{v:.2}")),
        trend
    );

    MarketRegime {
        spy_price,
        spy_ema20,
        spy_ema50,
        qqq_price,
        qqq_ema20,
        vix,
        high_vix,
        trend,
        summary,
    }
}
