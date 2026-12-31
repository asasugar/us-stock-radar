use std::collections::HashSet;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use chrono::{Datelike, Timelike, Utc, Weekday};
use chrono_tz::America::New_York;
use radar_core::{DecisionAction, RadarEngine};
use tracing::{info, warn};

use crate::RuntimeBundle;
use crate::notify::Notifier;
use radar_core::storage::RadarStore;

pub fn spawn_us_scheduler(runtime: Arc<RwLock<RuntimeBundle>>, store: Arc<RadarStore>) {
    tokio::spawn(async move {
        let mut triggered_slots: HashSet<String> = HashSet::new();
        info!("US Eastern scheduler loop started (hot-reload enabled)");

        loop {
            let (et_times, engine, notifier, cooldown_minutes) = {
                let guard = runtime.read().unwrap();
                (
                    guard.schedule_et_times.clone(),
                    guard.engine.clone(),
                    guard.notifier.clone(),
                    guard.alert_cooldown_minutes,
                )
            };

            let now_et = Utc::now().with_timezone(&New_York);
            let is_weekday = !matches!(now_et.weekday(), Weekday::Sat | Weekday::Sun);

            if is_weekday && !et_times.is_empty() {
                let hhmm = now_et.format("%H:%M").to_string();
                let date_slot = format!("{} {}", now_et.format("%Y-%m-%d"), hhmm);

                if et_times.contains(&hhmm) && !triggered_slots.contains(&date_slot) {
                    triggered_slots.insert(date_slot.clone());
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

/// Zero-token intraday price-level watchdog during US regular + extended hours (08:00 - 17:30 ET).
/// Reads latest poll interval, engine, and notifier dynamically so settings take effect without restart.
pub fn spawn_intraday_price_watcher(runtime: Arc<RwLock<RuntimeBundle>>, store: Arc<RadarStore>) {
    tokio::spawn(async move {
        info!("Intraday zero-token price watcher started (hot-reload enabled)");
        let mut last_poll = Instant::now();

        loop {
            tokio::time::sleep(Duration::from_secs(30)).await;

            let (poll_minutes, engine, notifier, cooldown_minutes) = {
                let guard = runtime.read().unwrap();
                (
                    guard.intraday_poll_minutes,
                    guard.engine.clone(),
                    guard.notifier.clone(),
                    guard.alert_cooldown_minutes,
                )
            };

            if poll_minutes == 0 || last_poll.elapsed() < Duration::from_secs(poll_minutes * 60) {
                continue;
            }
            last_poll = Instant::now();

            let now_et = Utc::now().with_timezone(&New_York);
            if matches!(now_et.weekday(), Weekday::Sat | Weekday::Sun) {
                continue;
            }
            let mins = now_et.hour() * 60 + now_et.minute();
            // 08:00 ET (480) to 17:30 ET (1050)
            if !(480..=1050).contains(&mins) {
                continue;
            }

            let items = match store.list_watchlist() {
                Ok(list) => list,
                Err(_) => continue,
            };

            for item in items {
                let Ok(Some((last_action, entry_low, entry_high, stop_loss, take_profit))) =
                    store.latest_decision_levels(&item.symbol)
                else {
                    continue;
                };

                let Ok((quote, _)) = engine.fetch_chart_bars(&item.symbol, "5d").await else {
                    continue;
                };

                let price = quote.price;
                let trigger = if price <= stop_loss {
                    Some((
                        "PRICE_STOP",
                        format!(
                            "🚨 [STOP HIT] {} spot ${:.2} ({:+.2}%) breached stop-loss ${:.2}\nReview position risk immediately (last action: {})",
                            item.symbol, price, quote.change_pct, stop_loss, last_action
                        ),
                    ))
                } else if price >= take_profit {
                    Some((
                        "PRICE_TARGET",
                        format!(
                            "🎯 [TARGET HIT] {} spot ${:.2} ({:+.2}%) reached target ${:.2}\nConsider trimming or trailing stop higher",
                            item.symbol, price, quote.change_pct, take_profit
                        ),
                    ))
                } else if price >= entry_low
                    && price <= entry_high
                    && matches!(last_action.as_str(), "BUY" | "WAIT_PULLBACK")
                {
                    Some((
                        "PRICE_ENTRY",
                        format!(
                            "🟢 [ENTRY ZONE] {} spot ${:.2} ({:+.2}%) pulled into ${:.2}~${:.2}\nStop ${:.2} | Target ${:.2} (open Radar to confirm latest card)",
                            item.symbol,
                            price,
                            quote.change_pct,
                            entry_low,
                            entry_high,
                            stop_loss,
                            take_profit
                        ),
                    ))
                } else {
                    None
                };

                if let Some((tag, msg)) = trigger
                    && store
                        .should_send_alert(&item.symbol, tag, cooldown_minutes)
                        .unwrap_or(false)
                {
                    match notifier.send_text(&msg).await {
                        Ok(true) => {
                            let _ = store.mark_alert_sent(&item.symbol, tag);
                        }
                        Ok(false) => {}
                        Err(e) => warn!("Intraday alert push failed for {}: {e}", item.symbol),
                    }
                }
            }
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
        match engine
            .analyze_with_position(&item.symbol, item.avg_cost, item.shares)
            .await
        {
            Ok(card) => {
                if let Err(e) = store.save_decision(&card) {
                    warn!(
                        "Failed to persist scheduled decision for {}: {e}",
                        item.symbol
                    );
                }
                let _ = store.record_api_calls(&card.api_calls);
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
