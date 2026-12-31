use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use chrono::{Datelike, Utc, Weekday};
use chrono_tz::America::New_York;
use radar_core::{DecisionAction, RadarEngine};
use tracing::{info, warn};

use crate::notify::Notifier;
use crate::storage::RadarStore;

pub fn spawn_us_scheduler(
    engine: Arc<RadarEngine>,
    store: Arc<RadarStore>,
    notifier: Arc<Notifier>,
    et_times: Vec<String>,
    cooldown_minutes: i64,
) {
    if et_times.is_empty() {
        return;
    }

    tokio::spawn(async move {
        let mut triggered_slots: HashSet<String> = HashSet::new();
        info!(
            "US Eastern scheduler active for slots: {}",
            et_times.join(", ")
        );

        loop {
            let now_et = Utc::now().with_timezone(&New_York);
            let is_weekday = !matches!(now_et.weekday(), Weekday::Sat | Weekday::Sun);

            if is_weekday {
                let hhmm = now_et.format("%H:%M").to_string();
                let date_slot = format!("{} {}", now_et.format("%Y-%m-%d"), hhmm);

                if et_times.contains(&hhmm) && !triggered_slots.contains(&date_slot) {
                    triggered_slots.insert(date_slot.clone());
                    // Keep memory bounded
                    if triggered_slots.len() > 64 {
                        triggered_slots.clear();
                        triggered_slots.insert(date_slot.clone());
                    }

                    info!("Running scheduled US watchlist scan at {date_slot} ET");
                    run_watchlist_scan(&engine, &store, &notifier, cooldown_minutes).await;
                }
            }

            tokio::time::sleep(Duration::from_secs(30)).await;
        }
    });
}

pub async fn run_watchlist_scan(
    engine: &RadarEngine,
    store: &RadarStore,
    notifier: &Notifier,
    cooldown_minutes: i64,
) {
    let items = match store.list_watchlist() {
        Ok(list) => list,
        Err(e) => {
            warn!("Failed to read watchlist for scheduled scan: {e}");
            return;
        }
    };

    for item in items {
        match engine.analyze(&item.symbol).await {
            Ok(card) => {
                if let Err(e) = store.save_decision(&card) {
                    warn!("Failed to persist scheduled decision for {}: {e}", item.symbol);
                }
                let action_str = format!("{:?}", card.action);
                let actionable = matches!(
                    card.action,
                    DecisionAction::Buy | DecisionAction::SellReduce
                ) || card.events.earnings_lock
                    || card.events.filing_alert;

                if actionable
                    && store
                        .should_send_alert(&item.symbol, &action_str, cooldown_minutes)
                        .unwrap_or(false)
                {
                    match notifier.send_card(&card).await {
                        Ok(true) => {
                            let _ = store.mark_alert_sent(&item.symbol, &action_str);
                        }
                        Ok(false) => {}
                        Err(e) => warn!("Alert push failed for {}: {e}", item.symbol),
                    }
                }
            }
            Err(e) => warn!("Scheduled analysis failed for {}: {e}", item.symbol),
        }
    }
}
