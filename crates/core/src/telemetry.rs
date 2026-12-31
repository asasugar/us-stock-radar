use reqwest::header::HeaderMap;

use crate::models::ProviderCallMetric;

fn header_i64(headers: &HeaderMap, names: &[&str]) -> Option<i64> {
    for &name in names {
        if let Some(val) = headers.get(name).and_then(|v| v.to_str().ok())
            && let Ok(n) = val.trim().parse::<i64>()
        {
            return Some(n);
        }
    }
    None
}

/// Extract standardized rate-limit telemetry from HTTP response headers (Finnhub, OpenAI, Alpaca, Brave).
pub fn metric_from_response(
    provider: &str,
    status: reqwest::StatusCode,
    headers: &HeaderMap,
) -> ProviderCallMetric {
    let rl_limit = header_i64(
        headers,
        &[
            "x-ratelimit-limit",
            "x-ratelimit-limit-requests",
            "ratelimit-limit",
        ],
    );
    let rl_remaining = header_i64(
        headers,
        &[
            "x-ratelimit-remaining",
            "x-ratelimit-remaining-requests",
            "ratelimit-remaining",
        ],
    );
    let rl_reset_epoch = header_i64(
        headers,
        &["x-ratelimit-reset", "ratelimit-reset"],
    );

    ProviderCallMetric {
        provider: provider.to_string(),
        ok: status.is_success(),
        rate_limited: status.as_u16() == 429,
        rl_limit,
        rl_remaining,
        rl_reset_epoch,
        prompt_tokens: None,
        completion_tokens: None,
    }
}

pub fn metric_error(provider: &str) -> ProviderCallMetric {
    ProviderCallMetric {
        provider: provider.to_string(),
        ok: false,
        rate_limited: false,
        rl_limit: None,
        rl_remaining: None,
        rl_reset_epoch: None,
        prompt_tokens: None,
        completion_tokens: None,
    }
}
