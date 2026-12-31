use anyhow::{Context, Result, bail};
use chrono::{DateTime, Utc};
use reqwest::Client;
use serde::Deserialize;

use crate::indicators::{compute_last_ema, compute_relative_strength};
use crate::models::{
    AnalystConsensus, FundamentalsSnapshot, MarketRegime, MarketTrend, OhlcvBar, OptionsSentiment,
    ProviderCallMetric, QuoteSnapshot, SectorContext,
};
use crate::telemetry::metric_from_response;

fn round2(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    (v * 100.0).round() / 100.0
}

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
    // Yahoo Finance `chartPreviousClose` reflects the start of the requested range (e.g. 2y ago),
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
        price: round2(price),
        prev_close: round2(prev_close),
        change_pct: round2(change_pct),
        pre_market_price: result.meta.pre_market_price,
        post_market_price: result.meta.post_market_price,
        currency: result.meta.currency.unwrap_or_else(|| "USD".to_string()),
        provider: "yahoo_finance".to_string(),
    };

    Ok((quote, bars))
}

/// Layer 1 market regime check using SPY, QQQ, and ^VIX (fail-open per symbol).
/// Also returns SPY and QQQ daily bars for zero-extra-cost Relative Strength computation.
pub async fn fetch_us_market_regime(
    client: &Client,
    high_vix_threshold: f64,
    warnings: &mut Vec<String>,
) -> (MarketRegime, Option<Vec<OhlcvBar>>, Option<Vec<OhlcvBar>>) {
    let (spy_res, qqq_res, vix_res) = tokio::join!(
        fetch_us_daily_bars(client, "SPY", "6mo"),
        fetch_us_daily_bars(client, "QQQ", "6mo"),
        fetch_us_daily_bars(client, "^VIX", "1mo"),
    );

    let (spy_price, spy_ema20, spy_ema50, spy_bars) = match spy_res {
        Ok((q, bars)) => {
            let closes: Vec<f64> = bars.iter().map(|b| b.close).collect();
            (
                Some(q.price),
                compute_last_ema(&closes, 20).map(round2),
                compute_last_ema(&closes, 50).map(round2),
                Some(bars),
            )
        }
        Err(e) => {
            warnings.push(format!("SPY regime unavailable: {e}"));
            (None, None, None, None)
        }
    };

    let (qqq_price, qqq_ema20, qqq_bars) = match qqq_res {
        Ok((q, bars)) => {
            let closes: Vec<f64> = bars.iter().map(|b| b.close).collect();
            (
                Some(q.price),
                compute_last_ema(&closes, 20).map(round2),
                Some(bars),
            )
        }
        Err(e) => {
            warnings.push(format!("QQQ regime unavailable: {e}"));
            (None, None, None)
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

    let regime = MarketRegime {
        spy_price,
        spy_ema20,
        spy_ema50,
        qqq_price,
        qqq_ema20,
        vix,
        high_vix,
        trend,
        summary,
    };

    (regime, spy_bars, qqq_bars)
}

#[derive(Debug, Deserialize)]
struct YahooOptionChainResp {
    #[serde(rename = "optionChain")]
    option_chain: YahooOptionChainBody,
}

#[derive(Debug, Deserialize)]
struct YahooOptionChainBody {
    result: Option<Vec<YahooOptionResult>>,
}

#[derive(Debug, Deserialize)]
struct YahooOptionResult {
    options: Option<Vec<YahooOptionExpiry>>,
}

#[derive(Debug, Deserialize)]
struct YahooOptionExpiry {
    #[serde(rename = "expirationDate")]
    expiration_date: Option<i64>,
    calls: Option<Vec<YahooOptionContract>>,
    puts: Option<Vec<YahooOptionContract>>,
}

#[derive(Debug, Deserialize)]
struct YahooOptionContract {
    strike: Option<f64>,
    #[serde(rename = "lastPrice")]
    last_price: Option<f64>,
    volume: Option<f64>,
    #[serde(rename = "openInterest")]
    open_interest: Option<f64>,
    #[serde(rename = "impliedVolatility")]
    implied_volatility: Option<f64>,
}

/// Fail-open near-term US options sentiment (Put/Call volume & OI ratio, ATM IV, Implied Move).
pub async fn fetch_us_options_sentiment(
    client: &Client,
    symbol: &str,
    spot_price: f64,
) -> Option<OptionsSentiment> {
    let clean = symbol.trim().to_uppercase();
    let url = format!("https://query1.finance.yahoo.com/v7/finance/options/{clean}");
    let resp = client
        .get(&url)
        .header("User-Agent", "Mozilla/5.0 (compatible; us-stock-radar/0.1)")
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body: YahooOptionChainResp = resp.json().await.ok()?;
    let expiry = body
        .option_chain
        .result?
        .into_iter()
        .next()?
        .options?
        .into_iter()
        .next()?;

    let calls = expiry.calls.unwrap_or_default();
    let puts = expiry.puts.unwrap_or_default();
    if calls.is_empty() && puts.is_empty() {
        return None;
    }

    let call_vol: f64 = calls.iter().filter_map(|c| c.volume).sum();
    let put_vol: f64 = puts.iter().filter_map(|p| p.volume).sum();
    let call_oi: f64 = calls.iter().filter_map(|c| c.open_interest).sum();
    let put_oi: f64 = puts.iter().filter_map(|p| p.open_interest).sum();

    let pc_vol = if call_vol > 10.0 {
        Some(round2(put_vol / call_vol))
    } else {
        None
    };
    let pc_oi = if call_oi > 10.0 {
        Some(round2(put_oi / call_oi))
    } else {
        None
    };

    let atm_call = calls.iter().min_by(|a, b| {
        let da = (a.strike.unwrap_or(0.0) - spot_price).abs();
        let db = (b.strike.unwrap_or(0.0) - spot_price).abs();
        da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
    });
    let atm_put = puts.iter().min_by(|a, b| {
        let da = (a.strike.unwrap_or(0.0) - spot_price).abs();
        let db = (b.strike.unwrap_or(0.0) - spot_price).abs();
        da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
    });

    let atm_iv_pct = match (
        atm_call.and_then(|c| c.implied_volatility),
        atm_put.and_then(|p| p.implied_volatility),
    ) {
        (Some(c), Some(p)) => Some(round2(((c + p) / 2.0) * 100.0)),
        (Some(c), None) => Some(round2(c * 100.0)),
        (None, Some(p)) => Some(round2(p * 100.0)),
        _ => None,
    };

    let implied_move_pct = if spot_price > 0.0 {
        match (
            atm_call.and_then(|c| c.last_price),
            atm_put.and_then(|p| p.last_price),
        ) {
            (Some(c), Some(p)) if c + p > 0.0 => Some(round2(((c + p) / spot_price) * 100.0)),
            _ => None,
        }
    } else {
        None
    };

    let expiration = expiry
        .expiration_date
        .and_then(|ts| DateTime::<Utc>::from_timestamp(ts, 0))
        .map(|dt| dt.format("%Y-%m-%d").to_string());

    let label = match pc_vol {
        Some(r) if r >= 1.25 => "BEARISH_HEDGING".to_string(),
        Some(r) if r <= 0.65 => "BULLISH_CALL_FLOW".to_string(),
        Some(_) => "BALANCED".to_string(),
        None => "LOW_LIQUIDITY".to_string(),
    };

    Some(OptionsSentiment {
        expiration,
        put_call_volume_ratio: pc_vol,
        put_call_oi_ratio: pc_oi,
        atm_iv_pct,
        implied_move_pct,
        label,
    })
}

#[derive(Debug, Deserialize)]
struct FinnhubMetricResp {
    metric: Option<serde_json::Map<String, serde_json::Value>>,
}

/// Fail-open lightweight fundamentals check via Finnhub `/stock/metric?metric=all` (free tier).
/// Also returns rate-limit telemetry extracted from Finnhub response headers.
pub async fn fetch_us_fundamentals(
    client: &Client,
    symbol: &str,
    finnhub_api_key: Option<&str>,
) -> (Option<FundamentalsSnapshot>, Option<ProviderCallMetric>) {
    let Some(key) = finnhub_api_key.filter(|k| !k.is_empty()) else {
        return (None, None);
    };
    let clean = symbol.trim().to_uppercase();
    let url = format!(
        "https://finnhub.io/api/v1/stock/metric?symbol={clean}&metric=all&token={key}"
    );
    let Ok(resp) = client.get(&url).send().await else {
        return (None, Some(crate::telemetry::metric_error("finnhub")));
    };
    let metric = metric_from_response("finnhub", resp.status(), resp.headers());
    if !resp.status().is_success() {
        return (None, Some(metric));
    }
    let Ok(body) = resp.json::<FinnhubMetricResp>().await else {
        return (None, Some(metric));
    };
    let Some(m) = body.metric else {
        return (None, Some(metric));
    };

    let num = |k: &str| {
        m.get(k)
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite())
            .map(round2)
    };

    let trailing_pe = num("peTTM").or_else(|| num("peNormalizedAnnual"));
    let forward_pe = num("forwardPE");
    let revenue_growth_yoy_pct =
        num("revenueGrowthQuarterlyYoy").or_else(|| num("revenueGrowthTTMYoy"));
    let gross_margin_pct = num("grossMarginTTM");
    let market_cap_b = num("marketCapitalization").map(|mc_m| round2(mc_m / 1000.0));
    let beta = num("beta");

    let mut flags = Vec::new();
    if let Some(pe) = forward_pe.or(trailing_pe) {
        if pe > 60.0 {
            flags.push(format!("RICH_VALUATION (PE {pe:.1}x)"));
        } else if pe < 0.0 {
            flags.push("UNPROFITABLE (Negative PE)".to_string());
        }
    }
    if let Some(rev) = revenue_growth_yoy_pct
        && rev < 0.0
    {
        flags.push(format!("REVENUE_CONTRACTION ({rev:+.1}% YoY)"));
    }
    if let Some(b) = beta
        && b >= 1.8
    {
        flags.push(format!("HIGH_BETA ({b:.2})"));
    }

    if trailing_pe.is_none()
        && forward_pe.is_none()
        && revenue_growth_yoy_pct.is_none()
        && market_cap_b.is_none()
    {
        return (None, Some(metric));
    }

    (
        Some(FundamentalsSnapshot {
            forward_pe,
            trailing_pe,
            revenue_growth_yoy_pct,
            gross_margin_pct,
            market_cap_b,
            beta,
            flags,
        }),
        Some(metric),
    )
}

#[derive(Debug, Deserialize)]
struct FinnhubProfileResp {
    #[serde(rename = "finnhubIndustry")]
    finnhub_industry: Option<String>,
}

fn map_sector_etf(symbol: &str, industry: Option<&str>) -> Option<(&'static str, &'static str)> {
    // High-signal direct mappings for popular US stocks (works even without Finnhub key)
    match symbol.trim().to_uppercase().as_str() {
        "NVDA" | "AMD" | "AVGO" | "TSM" | "INTC" | "QCOM" | "MU" | "ASML" | "ARM" | "MRVL" => {
            return Some(("Semiconductors", "SMH"));
        }
        "AAPL" | "MSFT" | "ORCL" | "CRM" | "ADBE" | "PLTR" | "NOW" | "PANW" | "CRWD" => {
            return Some(("Technology", "XLK"));
        }
        "GOOGL" | "GOOG" | "META" | "NFLX" | "DIS" | "SPOT" => {
            return Some(("Communication Services", "XLC"));
        }
        "AMZN" | "TSLA" | "HD" | "NKE" | "MCD" | "SBUX" | "BKNG" => {
            return Some(("Consumer Discretionary", "XLY"));
        }
        "JPM" | "BAC" | "GS" | "MS" | "V" | "MA" | "BRK-B" | "COIN" => {
            return Some(("Financials", "XLF"));
        }
        "LLY" | "UNH" | "JNJ" | "ABBV" | "MRK" | "PFE" | "TMO" => {
            return Some(("Healthcare", "XLV"));
        }
        "XOM" | "CVX" | "COP" | "SLB" | "OXY" => {
            return Some(("Energy", "XLE"));
        }
        "CAT" | "GE" | "BA" | "LMT" | "RTX" | "UPS" | "DE" => {
            return Some(("Industrials", "XLI"));
        }
        _ => {}
    }

    let ind = industry?.to_ascii_lowercase();
    if ind.contains("semiconductor") {
        Some(("Semiconductors", "SMH"))
    } else if ind.contains("tech") || ind.contains("software") || ind.contains("electronic") {
        Some(("Technology", "XLK"))
    } else if ind.contains("bank") || ind.contains("financ") || ind.contains("insur") {
        Some(("Financials", "XLF"))
    } else if ind.contains("health") || ind.contains("pharma") || ind.contains("biotech") {
        Some(("Healthcare", "XLV"))
    } else if ind.contains("energy") || ind.contains("oil") || ind.contains("gas") {
        Some(("Energy", "XLE"))
    } else if ind.contains("media") || ind.contains("telecom") || ind.contains("communication") {
        Some(("Communication Services", "XLC"))
    } else if ind.contains("retail") || ind.contains("auto") || ind.contains("consumer") {
        Some(("Consumer Discretionary", "XLY"))
    } else if ind.contains("industrial") || ind.contains("aerospace") || ind.contains("machinery") {
        Some(("Industrials", "XLI"))
    } else {
        None
    }
}

/// Fail-open US sector ETF trend & 20d relative strength vs sector.
pub async fn fetch_us_sector_context(
    client: &Client,
    symbol: &str,
    stock_bars: &[OhlcvBar],
    finnhub_api_key: Option<&str>,
) -> Option<SectorContext> {
    let mut mapped = map_sector_etf(symbol, None);

    if mapped.is_none()
        && let Some(key) = finnhub_api_key.filter(|k| !k.is_empty())
    {
        let clean = symbol.trim().to_uppercase();
        let url = format!("https://finnhub.io/api/v1/stock/profile2?symbol={clean}&token={key}");
        if let Ok(resp) = client.get(&url).send().await
            && resp.status().is_success()
            && let Ok(prof) = resp.json::<FinnhubProfileResp>().await
        {
            mapped = map_sector_etf(symbol, prof.finnhub_industry.as_deref());
        }
    }

    let (sector_name, etf_symbol) = mapped?;
    if etf_symbol.eq_ignore_ascii_case(symbol.trim()) {
        return None;
    }

    let (etf_quote, etf_bars) = fetch_us_daily_bars(client, etf_symbol, "6mo").await.ok()?;
    let closes: Vec<f64> = etf_bars.iter().map(|b| b.close).collect();
    let e20 = compute_last_ema(&closes, 20);
    let e50 = compute_last_ema(&closes, 50);
    let etf_trend = match (e20, e50) {
        (Some(a), Some(b)) if etf_quote.price > a && a >= b => MarketTrend::Bullish,
        (Some(a), Some(b)) if etf_quote.price < a && etf_quote.price < b => MarketTrend::Bearish,
        (Some(_), Some(_)) => MarketTrend::Neutral,
        _ => MarketTrend::Unknown,
    };
    let rs_vs_sector_20d_pct = compute_relative_strength(stock_bars, &etf_bars, 20);

    Some(SectorContext {
        sector_name: sector_name.to_string(),
        etf_symbol: etf_symbol.to_string(),
        etf_trend,
        rs_vs_sector_20d_pct,
    })
}

#[derive(Debug, Deserialize)]
struct FinnhubRecEntry {
    period: Option<String>,
    #[serde(rename = "strongBuy")]
    strong_buy: Option<i64>,
    buy: Option<i64>,
    hold: Option<i64>,
    sell: Option<i64>,
    #[serde(rename = "strongSell")]
    strong_sell: Option<i64>,
}

/// Fail-open Wall Street analyst recommendation consensus via Finnhub `/stock/recommendation`.
pub async fn fetch_us_analyst_consensus(
    client: &Client,
    symbol: &str,
    finnhub_api_key: Option<&str>,
) -> Option<AnalystConsensus> {
    let key = finnhub_api_key.filter(|k| !k.is_empty())?;
    let clean = symbol.trim().to_uppercase();
    let url = format!("https://finnhub.io/api/v1/stock/recommendation?symbol={clean}&token={key}");
    let resp = client.get(&url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let items: Vec<FinnhubRecEntry> = resp.json().await.ok()?;
    let latest = items.into_iter().next()?;
    let sb = latest.strong_buy.unwrap_or(0);
    let b = latest.buy.unwrap_or(0);
    let h = latest.hold.unwrap_or(0);
    let s = latest.sell.unwrap_or(0);
    let ss = latest.strong_sell.unwrap_or(0);
    let total = sb + b + h + s + ss;
    if total <= 0 {
        return None;
    }
    let buy_ratio_pct = round2(((sb + b) as f64 / total as f64) * 100.0);
    Some(AnalystConsensus {
        period: latest.period.unwrap_or_default(),
        strong_buy: sb,
        buy: b,
        hold: h,
        sell: s,
        strong_sell: ss,
        buy_ratio_pct,
    })
}
