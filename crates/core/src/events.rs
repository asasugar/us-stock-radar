use std::collections::HashMap;

use anyhow::{Context, Result};
use chrono::{Duration, NaiveDate, Utc};
use reqwest::Client;
use serde::Deserialize;

use crate::models::{EventGuardrails, NewsItem, SecFiling};

#[derive(Debug, Deserialize)]
struct SecTickerEntry {
    cik_str: u64,
    ticker: String,
}

#[derive(Debug, Deserialize)]
struct SecSubmissions {
    filings: SecFilingsWrapper,
}

#[derive(Debug, Deserialize)]
struct SecFilingsWrapper {
    recent: SecRecentFilings,
}

#[derive(Debug, Deserialize)]
struct SecRecentFilings {
    form: Vec<String>,
    #[serde(rename = "filingDate")]
    filing_date: Vec<String>,
    #[serde(rename = "accessionNumber")]
    accession_number: Vec<String>,
    #[serde(rename = "primaryDocDescription")]
    primary_doc_description: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
struct FinnhubNewsItem {
    headline: Option<String>,
    source: Option<String>,
    datetime: Option<i64>,
    url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FinnhubEarningsResp {
    #[serde(rename = "earningsCalendar")]
    earnings_calendar: Option<Vec<FinnhubEarningsEntry>>,
}

#[derive(Debug, Deserialize)]
struct FinnhubEarningsEntry {
    date: Option<String>,
    symbol: Option<String>,
}

/// Fetch recent SEC EDGAR 8-K / Form 4 filings for a US ticker (free, official API).
pub async fn fetch_sec_recent_filings(
    client: &Client,
    symbol: &str,
    sec_user_agent: &str,
    lookback_days: i64,
) -> Result<Vec<SecFiling>> {
    let clean = symbol.trim().to_uppercase();
    let tickers_map: HashMap<String, SecTickerEntry> = client
        .get("https://www.sec.gov/files/company_tickers.json")
        .header("User-Agent", sec_user_agent)
        .send()
        .await
        .context("failed to fetch SEC company_tickers.json")?
        .error_for_status()?
        .json()
        .await
        .context("failed to parse SEC company_tickers.json")?;

    let cik = tickers_map
        .values()
        .find(|e| e.ticker.eq_ignore_ascii_case(&clean))
        .map(|e| format!("{:010}", e.cik_str));

    let Some(cik_padded) = cik else {
        return Ok(Vec::new());
    };

    let sub_url = format!("https://data.sec.gov/submissions/CIK{cik_padded}.json");
    let subs: SecSubmissions = client
        .get(&sub_url)
        .header("User-Agent", sec_user_agent)
        .send()
        .await
        .with_context(|| format!("failed to fetch SEC submissions for {clean}"))?
        .error_for_status()?
        .json()
        .await
        .context("failed to parse SEC submissions JSON")?;

    let cutoff = Utc::now().date_naive() - Duration::days(lookback_days);
    let recent = subs.filings.recent;
    let descs = recent.primary_doc_description.unwrap_or_default();

    let mut out = Vec::new();
    let n = recent
        .form
        .len()
        .min(recent.filing_date.len())
        .min(recent.accession_number.len());

    for i in 0..n {
        let form = &recent.form[i];
        if !matches!(form.as_str(), "8-K" | "8-K/A" | "4" | "10-Q" | "10-K") {
            continue;
        }
        let date_str = &recent.filing_date[i];
        if let Ok(d) = NaiveDate::parse_from_str(date_str, "%Y-%m-%d")
            && d < cutoff
        {
            continue;
        }
        let desc = descs.get(i).cloned().unwrap_or_default();
        out.push(SecFiling {
            form: form.clone(),
            filing_date: date_str.clone(),
            description: if desc.is_empty() {
                format!("SEC Form {form}")
            } else {
                desc
            },
            accession_number: recent.accession_number[i].clone(),
        });
        if out.len() >= 5 {
            break;
        }
    }

    Ok(out)
}

async fn fetch_finnhub_news(
    client: &Client,
    symbol: &str,
    api_key: &str,
) -> Result<Vec<NewsItem>> {
    let today = Utc::now().date_naive();
    let from = today - Duration::days(3);
    let url = format!(
        "https://finnhub.io/api/v1/company-news?symbol={}&from={}&to={}&token={}",
        symbol.trim().to_uppercase(),
        from.format("%Y-%m-%d"),
        today.format("%Y-%m-%d"),
        api_key
    );
    let items: Vec<FinnhubNewsItem> = client
        .get(&url)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    Ok(items
        .into_iter()
        .filter_map(|item| {
            let headline = item.headline?.trim().to_string();
            if headline.is_empty() {
                return None;
            }
            let published_at = item
                .datetime
                .and_then(|ts| chrono::DateTime::<Utc>::from_timestamp(ts, 0))
                .map(|dt| dt.format("%Y-%m-%d %H:%M UTC").to_string())
                .unwrap_or_default();
            Some(NewsItem {
                headline,
                source: item.source.unwrap_or_else(|| "Finnhub".to_string()),
                published_at,
                url: item.url.unwrap_or_default(),
            })
        })
        .take(6)
        .collect())
}

async fn fetch_finnhub_next_earnings(
    client: &Client,
    symbol: &str,
    api_key: &str,
) -> Result<Option<NaiveDate>> {
    let today = Utc::now().date_naive();
    let to = today + Duration::days(45);
    let clean = symbol.trim().to_uppercase();
    let url = format!(
        "https://finnhub.io/api/v1/calendar/earnings?symbol={}&from={}&to={}&token={}",
        clean,
        today.format("%Y-%m-%d"),
        to.format("%Y-%m-%d"),
        api_key
    );
    let resp: FinnhubEarningsResp = client
        .get(&url)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    let next = resp
        .earnings_calendar
        .unwrap_or_default()
        .into_iter()
        .filter(|e| {
            e.symbol
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case(&clean))
        })
        .filter_map(|e| e.date.and_then(|d| NaiveDate::parse_from_str(&d, "%Y-%m-%d").ok()))
        .filter(|&d| d >= today)
        .min();

    Ok(next)
}

#[derive(Debug, Deserialize)]
struct YahooSearchResp {
    news: Option<Vec<YahooSearchNewsItem>>,
}

#[derive(Debug, Deserialize)]
struct YahooSearchNewsItem {
    title: Option<String>,
    publisher: Option<String>,
    link: Option<String>,
    #[serde(rename = "providerPublishTime")]
    provider_publish_time: Option<i64>,
}

/// Free zero-key fallback news via Yahoo Finance search endpoint.
async fn fetch_yahoo_news(client: &Client, symbol: &str) -> Result<Vec<NewsItem>> {
    let clean = symbol.trim().to_uppercase();
    let url = format!(
        "https://query1.finance.yahoo.com/v1/finance/search?q={clean}&quotesCount=0&newsCount=6"
    );
    let resp: YahooSearchResp = client
        .get(&url)
        .header("User-Agent", "Mozilla/5.0 (compatible; us-stock-radar/0.1)")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    Ok(resp
        .news
        .unwrap_or_default()
        .into_iter()
        .filter_map(|item| {
            let headline = item.title?.trim().to_string();
            if headline.is_empty() {
                return None;
            }
            let published_at = item
                .provider_publish_time
                .and_then(|ts| chrono::DateTime::<Utc>::from_timestamp(ts, 0))
                .map(|dt| dt.format("%Y-%m-%d %H:%M UTC").to_string())
                .unwrap_or_default();
            Some(NewsItem {
                headline,
                source: item.publisher.unwrap_or_else(|| "Yahoo Finance".to_string()),
                published_at,
                url: item.link.unwrap_or_default(),
            })
        })
        .take(6)
        .collect())
}

/// Collect Layer 1 event guardrails (SEC EDGAR + Finnhub/Yahoo news + Finnhub earnings) with fail-open semantics.
pub async fn fetch_event_guardrails(
    client: &Client,
    symbol: &str,
    sec_user_agent: &str,
    finnhub_api_key: Option<&str>,
    earnings_lock_days: i64,
    warnings: &mut Vec<String>,
) -> EventGuardrails {
    let sec_fut = fetch_sec_recent_filings(client, symbol, sec_user_agent, 7);

    let (sec_res, news_res, earnings_res) = if let Some(key) = finnhub_api_key.filter(|k| !k.is_empty()) {
        let (s, n, e) = tokio::join!(
            sec_fut,
            fetch_finnhub_news(client, symbol, key),
            fetch_finnhub_next_earnings(client, symbol, key),
        );
        (s, Some(n), Some(e))
    } else {
        warnings.push(
            "FINNHUB_API_KEY not set: earnings calendar disabled; using free Yahoo Finance news + SEC EDGAR"
                .to_string(),
        );
        (sec_fut.await, None, None)
    };

    let recent_sec_filings = match sec_res {
        Ok(list) => list,
        Err(e) => {
            warnings.push(format!("SEC EDGAR fetch degraded: {e}"));
            Vec::new()
        }
    };

    let mut recent_news = match news_res {
        Some(Ok(list)) => list,
        Some(Err(e)) => {
            warnings.push(format!("Finnhub news degraded, falling back to Yahoo Finance: {e}"));
            Vec::new()
        }
        None => Vec::new(),
    };

    if recent_news.is_empty() {
        match fetch_yahoo_news(client, symbol).await {
            Ok(list) => recent_news = list,
            Err(e) => warnings.push(format!("Yahoo Finance news fallback degraded: {e}")),
        }
    }

    let next_earnings = match earnings_res {
        Some(Ok(d)) => d,
        Some(Err(e)) => {
            warnings.push(format!("Finnhub earnings calendar degraded: {e}"));
            None
        }
        None => None,
    };

    let today = Utc::now().date_naive();
    let days_to_earnings = next_earnings.map(|d| (d - today).num_days());
    let earnings_lock = days_to_earnings.is_some_and(|d| d >= 0 && d <= earnings_lock_days);

    let filing_alert = recent_sec_filings
        .iter()
        .any(|f| matches!(f.form.as_str(), "8-K" | "8-K/A" | "4"));

    let mut flags = Vec::new();
    if earnings_lock {
        flags.push(format!(
            "EARNINGS_LOCK (in {}d on {})",
            days_to_earnings.unwrap_or(0),
            next_earnings
                .map(|d| d.format("%Y-%m-%d").to_string())
                .unwrap_or_default()
        ));
    }
    if filing_alert {
        flags.push(format!(
            "SEC_FILING_ALERT ({} recent 8-K/Form4)",
            recent_sec_filings.len()
        ));
    }

    EventGuardrails {
        next_earnings_date: next_earnings.map(|d| d.format("%Y-%m-%d").to_string()),
        days_to_earnings,
        earnings_lock,
        recent_sec_filings,
        filing_alert,
        recent_news,
        flags,
    }
}
