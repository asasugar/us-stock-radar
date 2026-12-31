use std::collections::HashMap;
use std::env;

use serde::{Deserialize, Serialize};

use crate::decision::DecisionConfig;

#[derive(Debug, Clone)]
pub struct NotifierConfig {
    pub telegram_bot_token: Option<String>,
    pub telegram_chat_id: Option<String>,
    pub discord_webhook_url: Option<String>,
}

pub const ALLOWED_SETTING_KEYS: &[&str] = &[
    "OPENAI_API_KEY",
    "OPENAI_BASE_URL",
    "OPENAI_MODEL",
    "FINNHUB_API_KEY",
    "BRAVE_API_KEY",
    "ALPACA_API_KEY",
    "ALPACA_API_SECRET",
    "SEC_USER_AGENT",
    "RADAR_MAX_BIAS_EMA20_PCT",
    "RADAR_MIN_RISK_REWARD",
    "RADAR_EARNINGS_LOCK_DAYS",
    "RADAR_HIGH_VIX_THRESHOLD",
    "RADAR_ACCESS_TOKEN",
    "RADAR_SCHEDULE_ET_TIMES",
    "RADAR_INTRADAY_POLL_MINUTES",
    "RADAR_ALERT_COOLDOWN_MINUTES",
    "TELEGRAM_BOT_TOKEN",
    "TELEGRAM_CHAT_ID",
    "DISCORD_WEBHOOK_URL",
];

pub const SECRET_SETTING_KEYS: &[&str] = &[
    "OPENAI_API_KEY",
    "FINNHUB_API_KEY",
    "BRAVE_API_KEY",
    "ALPACA_API_KEY",
    "ALPACA_API_SECRET",
    "RADAR_ACCESS_TOKEN",
    "TELEGRAM_BOT_TOKEN",
    "DISCORD_WEBHOOK_URL",
];

pub fn is_allowed_key(key: &str) -> bool {
    ALLOWED_SETTING_KEYS.contains(&key)
}

pub fn is_secret_key(key: &str) -> bool {
    SECRET_SETTING_KEYS.contains(&key)
}

pub fn mask_secret(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    if chars.len() <= 6 {
        return "***".to_string();
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}...{tail}")
}

#[derive(Debug, Clone, Serialize)]
pub struct SettingFieldView {
    pub key: String,
    pub is_secret: bool,
    pub is_set: bool,
    /// Plain value for non-secret keys; None for secret keys (never leak plaintext).
    pub value: Option<String>,
    /// Masked preview for secret keys (e.g. "sk-a...09e1").
    pub masked: Option<String>,
    /// "db" | "env" | "default"
    pub source: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateSettingsRequest {
    #[serde(default)]
    pub values: HashMap<String, String>,
    #[serde(default)]
    pub clear_keys: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct EffectiveSettings {
    pub decision: DecisionConfig,
    pub notifier: NotifierConfig,
    pub access_token: Option<String>,
    pub schedule_et_times: Vec<String>,
    pub intraday_poll_minutes: u64,
    pub alert_cooldown_minutes: i64,
    pub fields: Vec<SettingFieldView>,
}

fn resolve_raw(
    db: &HashMap<String, String>,
    key: &str,
    default: Option<&str>,
) -> (Option<String>, &'static str) {
    if let Some(v) = db
        .get(key)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        return (Some(v), "db");
    }
    if let Ok(v) = env::var(key) {
        let trimmed = v.trim().to_string();
        if !trimmed.is_empty() {
            return (Some(trimmed), "env");
        }
    }
    if let Some(d) = default {
        return (Some(d.to_string()), "default");
    }
    (None, "default")
}

fn default_for(key: &str) -> Option<&'static str> {
    match key {
        "OPENAI_BASE_URL" => Some("https://api.openai.com/v1"),
        "OPENAI_MODEL" => Some("gpt-4o-mini"),
        "SEC_USER_AGENT" => Some("us-stock-radar/0.1 (contact@example.com)"),
        "RADAR_MAX_BIAS_EMA20_PCT" => Some("6.0"),
        "RADAR_MIN_RISK_REWARD" => Some("2.0"),
        "RADAR_EARNINGS_LOCK_DAYS" => Some("3"),
        "RADAR_HIGH_VIX_THRESHOLD" => Some("25.0"),
        "RADAR_SCHEDULE_ET_TIMES" => Some("08:45,16:30"),
        "RADAR_INTRADAY_POLL_MINUTES" => Some("15"),
        "RADAR_ALERT_COOLDOWN_MINUTES" => Some("180"),
        _ => None,
    }
}

pub fn build_effective_settings(db: &HashMap<String, String>) -> EffectiveSettings {
    let get = |k: &str| resolve_raw(db, k, default_for(k)).0;
    let get_f64 = |k: &str, fallback: f64| {
        get(k)
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(fallback)
    };
    let get_i64 = |k: &str, fallback: i64| {
        get(k)
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(fallback)
    };
    let get_u64 = |k: &str, fallback: u64| {
        get(k)
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(fallback)
    };

    let decision = DecisionConfig {
        openai_api_key: get("OPENAI_API_KEY"),
        openai_base_url: get("OPENAI_BASE_URL")
            .unwrap_or_else(|| "https://api.openai.com/v1".to_string()),
        openai_model: get("OPENAI_MODEL").unwrap_or_else(|| "gpt-4o-mini".to_string()),
        finnhub_api_key: get("FINNHUB_API_KEY"),
        sec_user_agent: get("SEC_USER_AGENT")
            .unwrap_or_else(|| "us-stock-radar/0.1 (contact@example.com)".to_string()),
        max_bias_ema20_pct: get_f64("RADAR_MAX_BIAS_EMA20_PCT", 6.0),
        min_risk_reward: get_f64("RADAR_MIN_RISK_REWARD", 2.0),
        earnings_lock_days: get_i64("RADAR_EARNINGS_LOCK_DAYS", 3),
        high_vix_threshold: get_f64("RADAR_HIGH_VIX_THRESHOLD", 25.0),
    };

    let notifier = NotifierConfig {
        telegram_bot_token: get("TELEGRAM_BOT_TOKEN"),
        telegram_chat_id: get("TELEGRAM_CHAT_ID"),
        discord_webhook_url: get("DISCORD_WEBHOOK_URL"),
    };

    let access_token = get("RADAR_ACCESS_TOKEN");
    let schedule_et_times = get("RADAR_SCHEDULE_ET_TIMES")
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let intraday_poll_minutes = get_u64("RADAR_INTRADAY_POLL_MINUTES", 15);
    let alert_cooldown_minutes = get_i64("RADAR_ALERT_COOLDOWN_MINUTES", 180);

    let fields = ALLOWED_SETTING_KEYS
        .iter()
        .map(|&key| {
            let (val, src) = resolve_raw(db, key, default_for(key));
            let secret = is_secret_key(key);
            let is_set = val.as_deref().is_some_and(|v| !v.is_empty());
            SettingFieldView {
                key: key.to_string(),
                is_secret: secret,
                is_set,
                value: if secret { None } else { val.clone() },
                masked: if secret {
                    val.as_deref().map(mask_secret)
                } else {
                    None
                },
                source: src.to_string(),
            }
        })
        .collect();

    EffectiveSettings {
        decision,
        notifier,
        access_token,
        schedule_et_times,
        intraday_poll_minutes,
        alert_cooldown_minutes,
        fields,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_keys_are_masked_and_never_returned_as_plaintext() {
        let mut db = HashMap::new();
        db.insert(
            "OPENAI_API_KEY".to_string(),
            "sk-secret-value-123456".to_string(),
        );
        db.insert("OPENAI_MODEL".to_string(), "gpt-6.1-sol".to_string());

        let eff = build_effective_settings(&db);
        let key_field = eff
            .fields
            .iter()
            .find(|f| f.key == "OPENAI_API_KEY")
            .unwrap();
        assert!(key_field.is_secret);
        assert!(key_field.is_set);
        assert!(key_field.value.is_none());
        assert_eq!(key_field.masked.as_deref(), Some("sk-s...3456"));
        assert_eq!(key_field.source, "db");

        let model_field = eff.fields.iter().find(|f| f.key == "OPENAI_MODEL").unwrap();
        assert!(!model_field.is_secret);
        assert_eq!(model_field.value.as_deref(), Some("gpt-6.1-sol"));
    }
}
