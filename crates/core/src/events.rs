use std::collections::HashMap;

use anyhow::{Context, Result};
use chrono::{Datelike, Duration, NaiveDate, Utc, Weekday};
use reqwest::Client;
use serde::Deserialize;

use crate::models::{EventGuardrails, MacroEvent, NewsItem, SecFiling};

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
    #[serde(rename = "primaryDocument")]
    primary_document: Option<Vec<String>>,
    #[serde(rename = "primaryDocDescription")]
    primary_doc_description: Option<Vec<String>>,
    items: Option<Vec<serde_json::Value>>,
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

fn describe_8k_item(code: &str) -> &'static str {
    match code.trim() {
        "1.01" => "1.01 Material Agreement",
        "1.02" => "1.02 Termination of Agreement",
        "2.02" => "2.02 Results of Operations",
        "2.05" => "2.05 Restructuring / Layoffs",
        "2.06" => "2.06 Material Impairment",
        "3.02" => "3.02 Unregistered Equity Sale",
        "4.02" => "4.02 Non-Reliance on Financials",
        "5.02" => "5.02 Officer / Director Change",
        "7.01" => "7.01 Reg FD Disclosure",
        "8.01" => "8.01 Other Events",
        "9.01" => "9.01 Financial Exhibits",
        _ => "",
    }
}

/// Parse Form 4 XML `<transactionCode>` tags to distinguish open-market insider buys (P) vs sales (S).
async fn parse_form4_insider_action(
    client: &Client,
    cik_num: u64,
    accession: &str,
    primary_doc: &str,
    sec_user_agent: &str,
) -> Option<String> {
    let acc_clean = accession.replace('-', "");
    // SEC primaryDocument sometimes has an XSL prefix like `xslF345X05/form4.xml`; raw XML is the basename.
    let raw_doc = primary_doc.rsplit('/').next().unwrap_or(primary_doc);
    if !raw_doc.to_ascii_lowercase().ends_with(".xml") {
        return None;
    }
    let url = format!("https://www.sec.gov/Archives/edgar/data/{cik_num}/{acc_clean}/{raw_doc}");
    let resp = client
        .get(&url)
        .header("User-Agent", sec_user_agent)
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let xml = resp.text().await.ok()?;
    let has_buy = xml.contains("<transactionCode>P</transactionCode>");
    let has_sell = xml.contains("<transactionCode>S</transactionCode>");
    match (has_buy, has_sell) {
        (true, false) => Some("INSIDER_BUY".to_string()),
        (false, true) => Some("INSIDER_SELL".to_string()),
        (true, true) => Some("MIXED".to_string()),
        _ => None,
    }
}

/// Detect upcoming US macro risk events (FOMC rate decisions & first-Friday NFP) within 2 days.
pub fn detect_upcoming_macro_events(today: NaiveDate) -> Vec<MacroEvent> {
    // Scheduled FOMC rate decision dates (2025-2027)
    const FOMC_DATES: &[&str] = &[
        "2025-01-29", "2025-03-19", "2025-05-07", "2025-06-18",
        "2025-07-30", "2025-09-17", "2025-10-29", "2025-12-10",
        "2026-01-28", "2026-03-18", "2026-04-29", "2026-06-17",
        "2026-07-29", "2026-09-16", "2026-10-28", "2026-12-09",
        "2027-01-27", "2027-03-17", "2027-04-28", "2027-06-09",
        "2027-07-28", "2027-09-22", "2027-11-03", "2027-12-15",
    ];

    let mut events = Vec::new();

    for &ds in FOMC_DATES {
        if let Ok(d) = NaiveDate::parse_from_str(ds, "%Y-%m-%d") {
            let diff = (d - today).num_days();
            if (0..=2).contains(&diff) {
                events.push(MacroEvent {
                    name: "FOMC Rate Decision".to_string(),
                    date: ds.to_string(),
                    days_away: diff,
                });
            }
        }
    }

    // US Non-Farm Payrolls (NFP): first Friday of each month
    for offset in 0..=2 {
        let cand = today + Duration::days(offset);
        if cand.weekday() == Weekday::Fri && cand.day() <= 7 {
            events.push(MacroEvent {
                name: "US Non-Farm Payrolls (NFP)".to_string(),
                date: cand.format("%Y-%m-%d").to_string(),
                days_away: offset,
            });
        }
    }

    events
}

/// Fetch recent SEC EDGAR 8-K / Form 4 filings for a US ticker (free, official API)
/// with 8-K item decoding and Form 4 XML buy/sell semantic parsing.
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

    let Some(cik_num) = tickers_map
        .values()
        .find(|e| e.ticker.eq_ignore_ascii_case(&clean))
        .map(|e| e.cik_str)
    else {
        return Ok(Vec::new());
    };
    let cik_padded = format!("{cik_num:010}");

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
    let docs = recent.primary_document.unwrap_or_default();
    let items_list = recent.items.unwrap_or_default();

    let mut out = Vec::new();
    let mut form4_xml_checks = 0usize;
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

        let item_labels: Vec<String> = items_list
            .get(i)
            .map(|val| match val {
                serde_json::Value::Array(arr) => arr
                    .iter()
                    .filter_map(|x| x.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .map(|c| {
                        let mapped = describe_8k_item(c);
                        if mapped.is_empty() {
                            format!("Item {c}")
                        } else {
                            mapped.to_string()
                        }
                    })
                    .collect(),
                serde_json::Value::String(s) if !s.trim().is_empty() => {
                    let mapped = describe_8k_item(s);
                    vec![if mapped.is_empty() {
                        format!("Item {s}")
                    } else {
                        mapped.to_string()
                    }]
                }
                _ => Vec::new(),
            })
            .unwrap_or_default();

        let insider_action = if form == "4" && form4_xml_checks < 2 {
            form4_xml_checks += 1;
            if let Some(doc) = docs.get(i) {
                parse_form4_insider_action(
                    client,
                    cik_num,
                    &recent.accession_number[i],
                    doc,
                    sec_user_agent,
                )
                .await
            } else {
                None
            }
        } else {
            None
        };

        let desc = descs.get(i).cloned().unwrap_or_default();
        let description = if !item_labels.is_empty() {
            item_labels.join(", ")
        } else if let Some(ref act) = insider_action {
            format!("Form 4 ({act})")
        } else if desc.is_empty() {
            format!("SEC Form {form}")
        } else {
            desc
        };

        out.push(SecFiling {
            form: form.clone(),
            filing_date: date_str.clone(),
            description,
            accession_number: recent.accession_number[i].clone(),
            insider_action,
            item_labels,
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

/// Collect Layer 1 event guardrails (macro calendar + SEC EDGAR + Finnhub/Yahoo news + earnings).
pub async fn fetch_event_guardrails(
    client: &Client,
    symbol: &str,
    sec_user_agent: &str,
    finnhub_api_key: Option<&str>,
    earnings_lock_days: i64,
    warnings: &mut Vec<String>,
) -> EventGuardrails {
    let sec_fut = fetch_sec_recent_filings(client, symbol, sec_user_agent, 7);

    let (sec_res, news_res, earnings_res) =
        if let Some(key) = finnhub_api_key.filter(|k| !k.is_empty()) {
            let (s, n, e) = tokio::join!(
                sec_fut,
                fetch_finnhub_news(client, symbol, key),
                fetch_finnhub_next_earnings(client, symbol, key),
            );
            (s, Some(n), Some(e))
        } else {
            warnings.push(
                "FINNHUB_API_KEY not set: earnings calendar & fundamentals disabled; using Yahoo news + SEC EDGAR"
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
            warnings.push(format!(
                "Finnhub news degraded, falling back to Yahoo Finance: {e}"
            ));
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

    let macro_events = detect_upcoming_macro_events(today);
    let macro_alert = !macro_events.is_empty();

    let filing_alert = recent_sec_filings
        .iter()
        .any(|f| matches!(f.form.as_str(), "8-K" | "8-K/A" | "4"));
    let insider_buy_detected = recent_sec_filings
        .iter()
        .any(|f| f.insider_action.as_deref() == Some("INSIDER_BUY"));
    let insider_sell_detected = recent_sec_filings
        .iter()
        .any(|f| f.insider_action.as_deref() == Some("INSIDER_SELL"));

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
    if macro_alert {
        let names: Vec<String> = macro_events
            .iter()
            .map(|e| format!("{} ({}d)", e.name, e.days_away))
            .collect();
        flags.push(format!("MACRO_EVENT_ALERT ({})", names.join(", ")));
    }
    if insider_buy_detected {
        flags.push("INSIDER_BUY_FORM4".to_string());
    }
    if insider_sell_detected {
        flags.push("INSIDER_SELL_FORM4".to_string());
    }
    if filing_alert && !insider_buy_detected && !insider_sell_detected {
        flags.push(format!(
            "SEC_FILING_ALERT ({} recent 8-K/Form4)",
            recent_sec_filings.len()
        ));
    }

    EventGuardrails {
        next_earnings_date: next_earnings.map(|d| d.format("%Y-%m-%d").to_string()),
        days_to_earnings,
        earnings_lock,
        macro_events,
        macro_alert,
        recent_sec_filings,
        filing_alert,
        insider_buy_detected,
        insider_sell_detected,
        recent_news,
        flags,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macro_calendar_detects_fomc_and_first_friday_nfp() {
        let pre_fomc = NaiveDate::from_ymd_opt(2026, 3, 17).unwrap();
        let evs = detect_upcoming_macro_events(pre_fomc);
        assert!(evs.iter().any(|e| e.name.contains("FOMC") && e.days_away == 1));

        let pre_nfp = NaiveDate::from_ymd_opt(2026, 5, 1).unwrap(); // Friday May 1
        let evs2 = detect_upcoming_macro_events(pre_nfp);
        assert!(evs2.iter().any(|e| e.name.contains("NFP") && e.days_away == 0));
    }
}
