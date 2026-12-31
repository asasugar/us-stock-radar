use anyhow::Result;
use chrono::Utc;
use chrono_tz::America::New_York;
use radar_core::DecisionCard;
use reqwest::Client;
use tracing::warn;

#[derive(Debug, Clone)]
pub struct NotifierConfig {
    pub telegram_bot_token: Option<String>,
    pub telegram_chat_id: Option<String>,
    pub discord_webhook_url: Option<String>,
}

pub struct Notifier {
    client: Client,
    config: NotifierConfig,
}

impl Notifier {
    pub fn new(config: NotifierConfig) -> Self {
        Self {
            client: Client::new(),
            config,
        }
    }

    pub fn has_telegram(&self) -> bool {
        self.config.telegram_bot_token.is_some() && self.config.telegram_chat_id.is_some()
    }

    pub fn has_discord(&self) -> bool {
        self.config.discord_webhook_url.is_some()
    }

    pub fn is_configured(&self) -> bool {
        self.has_telegram() || self.has_discord()
    }

    pub async fn send_text(&self, msg: &str) -> Result<bool> {
        if !self.is_configured() {
            return Ok(false);
        }

        let mut sent_any = false;

        if let (Some(token), Some(chat_id)) = (
            self.config.telegram_bot_token.as_deref(),
            self.config.telegram_chat_id.as_deref(),
        ) {
            let url = format!("https://api.telegram.org/bot{token}/sendMessage");
            let payload = serde_json::json!({
                "chat_id": chat_id,
                "text": msg,
                "disable_web_page_preview": true,
            });
            match self.client.post(&url).json(&payload).send().await {
                Ok(resp) if resp.status().is_success() => sent_any = true,
                Ok(resp) => warn!("Telegram push failed with HTTP {}", resp.status()),
                Err(e) => warn!("Telegram push error: {e}"),
            }
        }

        if let Some(webhook) = self.config.discord_webhook_url.as_deref() {
            let payload = serde_json::json!({ "content": msg });
            match self.client.post(webhook).json(&payload).send().await {
                Ok(resp) if resp.status().is_success() => sent_any = true,
                Ok(resp) => warn!("Discord push failed with HTTP {}", resp.status()),
                Err(e) => warn!("Discord push error: {e}"),
            }
        }

        Ok(sent_any)
    }

    pub async fn send_card(&self, card: &DecisionCard) -> Result<bool> {
        let msg = format_alert_message(card);
        self.send_text(&msg).await
    }

    pub async fn send_test(&self) -> Result<bool> {
        let now_et = Utc::now()
            .with_timezone(&New_York)
            .format("%Y-%m-%d %H:%M:%S %Z");
        let msg = format!(
            "[US Radar] Notification test succeeded ✅\nMarket Time: {now_et}\nEntry/stop/target triggers and scheduled US scans will be delivered here."
        );
        self.send_text(&msg).await
    }
}

fn format_alert_message(card: &DecisionCard) -> String {
    let mut lines = vec![
        format!(
            "[US Radar] {} ${:.2} ({:+.2}%)",
            card.symbol, card.quote.price, card.quote.change_pct
        ),
        format!(
            "Action: {} | Confidence {}/100 | Tech {}/100",
            card.action.label(),
            card.confidence,
            card.technical.technical_score
        ),
        format!("Summary: {}", card.one_liner),
        format!(
            "Entry: ${:.2}~${:.2} | Stop: ${:.2} (-{:.1}%) | Target: ${:.2} (+{:.1}%) | R:R {:.2}:1",
            card.trade_plan.entry_low,
            card.trade_plan.entry_high,
            card.trade_plan.stop_loss,
            card.trade_plan.risk_pct,
            card.trade_plan.take_profit,
            card.trade_plan.reward_pct,
            card.trade_plan.risk_reward
        ),
        format!("Regime: {}", card.regime.summary),
    ];

    if !card.events.flags.is_empty() {
        lines.push(format!("Guardrails: {}", card.events.flags.join(" | ")));
    }
    if card.overridden_by_guardrail {
        lines.push(format!("Risk Override: {}", card.override_reasons.join("; ")));
    }
    lines.push(format!("Digest: {} | {}", card.run_digest, card.market_time_et));
    lines.join("\n")
}
